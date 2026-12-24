#!/bin/sh
# CONFIGURE-DIFF driver: configure every package of a list against stock trixie and against libniji's system
# flavour, extract every probe answer and diff them. See README.md.
# Usage: cdiff.sh -m <mirror url> -k <keyring> -d <libniji system debs dir> -o <run dir> [-j <parallel>]
#                 [-s <stock239 debdir>] [-S <k>/<n>] <pkglist>
#   pkglist: lines "<source package> <version|->"; "-" = trixie's version. Duplicate package names keep the last entry.
#   -S <k>/<n>: run deterministic shard k of n (0 <= k < n, round-robin over pkglist) into <run>/shard-<k>,
#               sharing <run>/base.tar safely across shards; runs pkg.sh + extract.py and skips after.sh
#               (combine shards with merge.sh).
# Output: <run>/pkgs/<pkg>/out/{status.txt,*.log,stockA.tar,stockB.tar,niji.tar}, <run>/probes/<pkg>.<side>.tsv,
#         <run>/diff.tsv (every differing probe), <run>/summary.txt (per package: compared, noisy, differing),
#         <run>/{signals.tsv,rerun.list,rerun.tsv,differing.tar} (after.sh: the one rerun of a package whose
#         difference may be a conftest ended by a signal, and every differing package's out/*.tar).
#   CDIFF_TMPDIR: TMPDIR for the chroots (default <run>/tmp, or <run>/shard-<k>/tmp when sharded).
#   CDIFF_PKG: one-package runner (default pkg.sh beside this script).
set -u
H=$(cd "$(dirname "$0")" && pwd)
PKG=${CDIFF_PKG:-$H/pkg.sh}
#   -s <dir>: stock 2.39's libc6, libc-bin, libc6-dev, libc-dev-bin (Ubuntu noble) for the second stock side
#   ("s239", configured after the niji side); diff.py then classes each differing row libniji-vs-both or 2.41-only.
J=8; M=; K=; D=; R=; S=; SHARD=
while getopts m:k:d:o:j:s:S: o; do case $o in m) M=$OPTARG;; k) K=$OPTARG;; d) D=$OPTARG;; o) R=$OPTARG;; j) J=$OPTARG;;
    s) S=$OPTARG;; S) SHARD=$OPTARG;;
    *) echo "usage: cdiff.sh -m mirror -k keyring -d debdir -o rundir [-j N] [-s stock239debdir] [-S K/N] pkglist" >&2; exit 2;;
    esac; done
shift $((OPTIND - 1))
LIST=${1:?pkglist}
[ -n "$M" ] && [ -n "$K" ] && [ -n "$D" ] && [ -n "$R" ] || { echo "cdiff: -m -k -d -o are required" >&2; exit 2; }

SHARD_K=; SHARD_N=
if [ -n "$SHARD" ]; then
    case $SHARD in
        */*) SHARD_K=${SHARD%%/*}; SHARD_N=${SHARD#*/} ;;
        *) echo "cdiff: -S requires K/N (0 <= K < N)" >&2; exit 2 ;;
    esac
    case $SHARD_K in ''|*[!0-9]*) echo "cdiff: bad shard index: $SHARD" >&2; exit 2 ;; esac
    case $SHARD_N in ''|*[!0-9]*) echo "cdiff: bad shard count: $SHARD" >&2; exit 2 ;; esac
    [ "$SHARD_N" -ge 1 ] && [ "$SHARD_K" -ge 0 ] && [ "$SHARD_K" -lt "$SHARD_N" ] || {
        echo "cdiff: -S requires 0 <= K < N (got $SHARD)" >&2; exit 2
    }
fi

mkdir -p "$R"
R=$(cd "$R" && pwd)
chmod 0755 "$R"
if [ -n "$SHARD" ]; then
    WORK=$R/shard-$SHARD_K
    rm -rf "$WORK"
else
    WORK=$R
fi
mkdir -p "$WORK/tmp" "$WORK/stage/y/debs" "$WORK/pkgs" "$WORK/probes"
export TMPDIR=${CDIFF_TMPDIR:-$WORK/tmp}
cp "$H/inside.sh" "$H/cfgrules.sh" "$WORK/stage/y/"
cp "$D"/libc6_*.deb "$D"/libc-bin_*.deb "$D"/libc6-dev_*.deb "$D"/libc-dev-bin_*.deb "$WORK/stage/y/debs/" || exit 1
if [ -n "$S" ]; then
    mkdir -p "$WORK/stage/y/debs239"
    cp "$S"/libc6_2.39-*.deb "$S"/libc-bin_2.39-*.deb "$S"/libc6-dev_2.39-*.deb "$S"/libc-dev-bin_2.39-*.deb         "$WORK/stage/y/debs239/" || exit 1
    ls "$WORK/stage/y/debs239" | sed 's/^/cdiff: stock 2.39 deb /'
fi
# The unshared root cannot read a keyring under a private home: use a readable copy.
cp "$K" "$WORK/stage/keyring.gpg" || exit 1
K=$WORK/stage/keyring.gpg
chmod -R a+rX "$WORK/stage"; chmod 0755 "$WORK" "$WORK/stage/y/cfgrules.sh"
ls "$WORK/stage/y/debs" | sed 's/^/cdiff: libniji deb /'
if [ ! -f "$R/base.tar" ] || [ ! -s "$R/base.tar" ]; then
    _mkbase='
        R=$1; K=$2; M=$3
        if [ ! -f "$R/base.tar" ] || [ ! -s "$R/base.tar" ]; then
            tmp="$R/base.tmp.$$.tar"
            rm -rf "$tmp"
            mmdebstrap --mode=unshare --variant=apt --format=tar --keyring="$K" \
                --include=build-essential,dpkg-dev,fakeroot,file,debhelper,ca-certificates \
                trixie "$tmp" "deb $M trixie main" "deb-src $M trixie main" > "$R/base.$$.log" 2>&1 \
                || { echo "cdiff: base tarball failed"; tail -5 "$R/base.$$.log"; rm -rf "$tmp"; exit 1; }
            mv -f "$tmp" "$R/base.tar"
            mv -f "$R/base.$$.log" "$R/base.log"
        fi
    '
    if command -v flock >/dev/null 2>&1; then
        flock "$R/.base.lock" sh -c "$_mkbase" _ "$R" "$K" "$M" || exit 1
    else
        sh -c "$_mkbase" _ "$R" "$K" "$M" || exit 1
    fi
fi
export CDIFF_BASE=$R/base.tar CDIFF_STAGE=$WORK/stage
# Normalise and deduplicate by package name, keeping the last occurrence in kept-entry order.
_dedup_pkglist='
    !/^#/ && NF { n++; pkg[n] = $1; ver[n] = ($2 == "" ? "-" : $2); last[$1] = n }
    END { for (i = 1; i <= n; i++) if (last[pkg[i]] == i) print pkg[i], ver[i] }
'
if [ -n "$SHARD" ]; then
    awk "$_dedup_pkglist" "$LIST" > "$WORK/pkglist.full" || exit 1
    awk -v k="$SHARD_K" -v n="$SHARD_N" '(NR - 1) % n == k' "$WORK/pkglist.full" > "$WORK/pkglist"
    echo "cdiff: shard $SHARD_K/$SHARD_N: $(wc -l < "$WORK/pkglist") of $(wc -l < "$WORK/pkglist.full") packages, $J at a time"
    if [ -s "$WORK/pkglist" ]; then
        xargs -P "$J" -L 1 sh "$PKG" "$WORK" < "$WORK/pkglist" > "$WORK/pkgs.txt" 2>&1
    else
        : > "$WORK/pkgs.txt"
    fi
    python3 "$H/extract.py" "$WORK" || exit 1
    printf 'shard=%s/%s\npackages=%s\ndone=1\n' "$SHARD_K" "$SHARD_N" "$(wc -l < "$WORK/pkglist" | tr -d ' ')" > "$WORK/shard.meta.tmp"
    mv -f "$WORK/shard.meta.tmp" "$WORK/shard.meta"
    echo "cdiff: shard $SHARD_K/$SHARD_N done"
else
    awk "$_dedup_pkglist" "$LIST" > "$R/pkglist" || exit 1
    echo "cdiff: $(wc -l < "$R/pkglist") packages, $J at a time"
    if [ -s "$R/pkglist" ]; then
        xargs -P "$J" -L 1 sh "$PKG" "$R" < "$R/pkglist" > "$R/pkgs.txt" 2>&1
    else
        : > "$R/pkgs.txt"
    fi
    # Extract, diff, rerun once the packages whose difference may be a killed conftest, keep the probe tars (after.sh).
    sh "$H/after.sh" "$R" "$J"
fi
