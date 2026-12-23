#!/bin/sh
# CONFIGURE-DIFF merge: combine completed shard dirs (<run>/shard-0..shard-(N-1) from cdiff.sh -S K/N) into one
# unified run dir (<run>), run after.sh (extract --missing, diff, signals, one-time rerun, final diff, differing.tar)
# and run the stockA-vs-stockB control (diff.py --sides stockA,stockB).
# Usage: merge.sh <run dir> <shards> [parallel]
set -u
H=$(cd "$(dirname "$0")" && pwd)
R=${1:?run dir}
N=${2:?shard count}
J=${3:-8}

case $N in ''|*[!0-9]*) echo "merge: shard count must be a positive integer (got $N)" >&2; exit 2 ;; esac
[ "$N" -ge 1 ] || { echo "merge: shard count must be >= 1 (got $N)" >&2; exit 2; }
[ -d "$R" ] || { echo "merge: run dir $R does not exist" >&2; exit 1; }
R=$(cd "$R" && pwd)
[ -f "$R/base.tar" ] && [ -s "$R/base.tar" ] || { echo "merge: missing base tarball $R/base.tar" >&2; exit 1; }

k=0
while [ "$k" -lt "$N" ]; do
    SD=$R/shard-$k
    [ -d "$SD" ] || { echo "merge: missing shard dir $SD" >&2; exit 1; }
    [ -f "$SD/shard.meta" ] || { echo "merge: incomplete shard $k (no shard.meta)" >&2; exit 1; }
    grep -qx "shard=$k/$N" "$SD/shard.meta" || { echo "merge: shard $k metadata mismatch" >&2; exit 1; }
    grep -qx "done=1" "$SD/shard.meta" || { echo "merge: shard $k did not finish" >&2; exit 1; }
    [ -f "$SD/pkglist.full" ] || { echo "merge: shard $k lacks pkglist.full" >&2; exit 1; }
    if [ "$k" -gt 0 ] && ! cmp -s "$R/shard-0/pkglist.full" "$SD/pkglist.full"; then
        echo "merge: shard $k pkglist differs from shard 0" >&2
        exit 1
    fi
    k=$((k + 1))
done
[ -d "$R/shard-0/stage" ] || { echo "merge: shard 0 lacks stage/" >&2; exit 1; }

rm -rf "$R/pkgs" "$R/probes" "$R/stage" "$R/rerun" \
    "$R/diff.tsv" "$R/as241.tsv" "$R/noise.tsv" "$R/summary.txt" \
    "$R/diff-stockA-stockB.tsv" "$R/noise-stockA-stockB.tsv" "$R/summary-stockA-stockB.txt" \
    "$R/signals.tsv" "$R/rerun.list" "$R/rerun.tsv" "$R/differing.list" "$R/differing.tar" \
    "$R/pkgs.txt" "$R/retries.txt"
mkdir -p "$R/tmp" "$R/pkgs" "$R/probes"
cp -a "$R/shard-0/stage" "$R/stage" || exit 1
cp "$R/shard-0/pkglist.full" "$R/pkglist" || exit 1
: > "$R/pkgs.txt"

k=0
while [ "$k" -lt "$N" ]; do
    SD=$R/shard-$k
    for p in "$SD/pkgs/"*; do
        [ -e "$p" ] || continue
        name=${p##*/}
        if [ -e "$R/pkgs/$name" ]; then
            echo "merge: duplicate package $name in shard $k" >&2
            exit 1
        fi
        cp -al "$p" "$R/pkgs/$name" 2>/dev/null || cp -a "$p" "$R/pkgs/$name" || exit 1
    done
    for f in "$SD/probes/"*; do
        [ -f "$f" ] || continue
        cp -p "$f" "$R/probes/" || exit 1
    done
    [ -f "$SD/pkgs.txt" ] && cat "$SD/pkgs.txt" >> "$R/pkgs.txt"
    [ -f "$SD/retries.txt" ] && cat "$SD/retries.txt" >> "$R/retries.txt"
    k=$((k + 1))
done

export TMPDIR=${CDIFF_TMPDIR:-$R/tmp}
export CDIFF_BASE=$R/base.tar
export CDIFF_STAGE=$R/stage
export CDIFF_EXTRACTED=1

sh "$H/after.sh" "$R" "$J" || exit $?
python3 "$H/diff.py" "$R" --sides stockA,stockB || exit $?
