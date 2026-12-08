#!/bin/sh
# run.sh - DL-22 black-box probe of dlmopen (N-1..N-11, see probe.c). Builds in SCRATCH (created,
# must not exist) and prints the record. Public interfaces only; the reference's loader and libraries
# are only executed. With LIELLA_LDSO set to libniji's ld.so, the same probe also runs under it.
#   sh tools/probe/dl/namespaces/run.sh SCRATCH
set -u
SRC=$(cd "$(dirname "$0")" && pwd)
W=${1:?usage: run.sh SCRATCH}
[ -e "$W" ] && { echo "run.sh: $W exists" >&2; exit 2; }
mkdir -p "$W" || exit 2
W=$(cd "$W" && pwd)
CC=${CC:-cc}
export LC_ALL=C
unset LD_LIBRARY_PATH LD_PRELOAD LD_BIND_NOW GLIBC_TUNABLES 2>/dev/null
lib() { n=$1; shift; $CC -std=gnu17 -O1 -fPIC -shared "$@" -o "$W/lib$n.so" "$SRC/lib.c" || exit 2; }
lib C
lib T -DTLS
lib G -DGDEF
lib U -DGUSE
$CC -std=gnu17 -O1 -rdynamic -o "$W/probe" "$SRC/probe.c" || exit 2
echo "== namespaces (DL-22), reference"
timeout 120 "$W/probe" "$W" 2>&1 | sed "s|$W|<dir>|g"
echo "== N-5 with glibc.rtld.optional_static_tls=1048576"
GLIBC_TUNABLES=glibc.rtld.optional_static_tls=1048576 timeout 120 "$W/probe" "$W" 5 2>&1 | sed "s|$W|<dir>|g"
if [ -n "${LIELLA_LDSO:-}" ]; then
    echo "== namespaces (DL-22), libniji"
    timeout 120 "$LIELLA_LDSO" "$W/probe" "$W" 2>&1 | sed "s|$W|<dir>|g"
fi
