#!/bin/sh
# tools/deb/source.sh: libniji's Debian source package (niji_<version>.dsc, the orig tarball and the debian
# tarball), whose dpkg-buildpackage writes the nine packages tools/deb/build.sh writes (debian/rules).
#
#   tools/deb/source.sh [--out DIR] [--work DIR]
#       From a git tree: the committed HEAD is exported (git archive). From a copy without .git (a build
#       host's role directory): its files as they are, without target/, .git and cargo's build directories,
#       as the commit NIJI_DEB_COMMIT names, at SOURCE_DATE_EPOCH (both required there), as build.sh does.
#       Writes OUT (default target/deb-source; work directory target/deb-source-work):
#         niji_<upstream>.orig.tar.xz   the exported tree without debian/, as niji-<upstream>/
#         niji_<version>.debian.tar.xz  debian/ with the snapshot's changelog entry
#         niji_<version>.dsc            unsigned
#
# Version: the system flavour's (tools/deb/version.sh: 2.39+niji<YYYYMMDD>.<n>-<rev>, NIJI_DEB_SERIAL and
# NIJI_DEB_REVISION); <upstream> is it without -<rev>. The changelog entry names the full commit id and
# has the commit's time as its date, which dpkg-buildpackage turns into the build's SOURCE_DATE_EPOCH.
#
# Deterministic for a commit: the orig tarball is GNU tar over the exported files with sorted names, every
# time the commit's, owner and group 0 without names and modes u=rwX,go=rX (git records only 644 and 755),
# then xz -9 on one thread; dpkg-source writes the debian tarball and the .dsc (it clamps times to
# SOURCE_DATE_EPOCH). The same commit gives the same three files with the same tar, xz and dpkg-source.
set -eu
umask 022
export LC_ALL=C TZ=UTC

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
out=$root/target/deb-source
work=$root/target/deb-source-work
while [ $# -gt 0 ]; do
    case $1 in
        --out) out=$2; shift 2 ;;
        --work) work=$2; shift 2 ;;
        *) echo "usage: tools/deb/source.sh [--out DIR] [--work DIR]" >&2; exit 2 ;;
    esac
done
maint=${DEB_MAINTAINER:-Liella Maintainers <liella@koiren.ai>}

rm -rf "$work"
mkdir -p "$work/tree"
if git -C "$root" rev-parse -q --verify HEAD > /dev/null 2>&1; then
    commit=$(git -C "$root" rev-parse HEAD)
    epoch=${SOURCE_DATE_EPOCH:-$(git -C "$root" log -1 --format=%ct HEAD)}
    if [ -n "$(git -C "$root" status --porcelain --untracked-files=no)" ]; then
        echo "source.sh: note: the tree has uncommitted changes; they are not in the source package (HEAD is)"
    fi
    git -C "$root" archive --format=tar -o "$work/tree.tar" HEAD
else
    if [ -z "${NIJI_DEB_COMMIT:-}" ] || [ -z "${SOURCE_DATE_EPOCH:-}" ]; then
        echo "source.sh: $root is not a git tree: set NIJI_DEB_COMMIT and SOURCE_DATE_EPOCH" >&2
        exit 2
    fi
    commit=$NIJI_DEB_COMMIT
    epoch=$SOURCE_DATE_EPOCH
    echo "source.sh: note: $root is not a git tree; its files are the source of commit $commit"
    tar -C "$root" --exclude=./target --exclude=./.git --exclude-caches-all -cf "$work/tree.tar" .
fi
case $commit in
    *[!0-9a-f]*) echo "source.sh: commit $commit: the full hexadecimal id" >&2; exit 2 ;;
esac
[ "${#commit}" -eq 40 ] || { echo "source.sh: commit $commit: the full 40-digit id" >&2; exit 2; }
version=$(sh "$here/version.sh" system "$epoch" "$commit")
upstream=${version%-*}
src=$work/tree/niji-$upstream
mkdir -p "$src"
tar -x -C "$src" -f "$work/tree.tar"
rm -f "$work/tree.tar"
[ -x "$src/debian/rules" ] || { echo "source.sh: the tree has no executable debian/rules" >&2; exit 1; }

# The orig tarball: everything but debian/.
tar -C "$work/tree" --format=gnu --sort=name --mtime="@$epoch" --owner=0 --group=0 --numeric-owner \
    --mode=u=rwX,go=rX --exclude="niji-$upstream/debian" -cf "$work/orig.tar" "niji-$upstream"
xz -T1 -9 -c "$work/orig.tar" > "$work/tree/niji_$upstream.orig.tar.xz"
rm -f "$work/orig.tar"

# The changelog entry of this snapshot (debian/rules reads the commit and the version from it).
day=$(date -u -d "@$epoch" +%Y-%m-%d)
printf 'niji (%s) unstable; urgency=medium\n\n  * Snapshot %s.%s of libniji commit %s.\n\n -- %s  %s\n' \
    "$version" "$day" "${NIJI_DEB_SERIAL:-1}" "$commit" "$maint" "$(date -u -d "@$epoch" -R)" > "$src/debian/changelog"

(cd "$work/tree" && SOURCE_DATE_EPOCH=$epoch dpkg-source --build "niji-$upstream" > "$work/dpkg-source.log" 2>&1) ||
    { cat "$work/dpkg-source.log" >&2; exit 1; }
mkdir -p "$out"
for f in "niji_$upstream.orig.tar.xz" "niji_$version.debian.tar.xz" "niji_$version.dsc"; do
    cp "$work/tree/$f" "$out/$f"
    echo "source.sh: $(sha256sum "$out/$f" | cut -c1-64)  $out/$f"
done
