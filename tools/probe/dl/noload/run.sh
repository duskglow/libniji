#!/bin/sh
# run.sh SCRATCH NIJI_DIR - DLOPEN-NOLOAD-ERROR: which failing dl* calls leave a dlerror text
# (RTLD_NOLOAD misses of each cause and of each kind of refused file, dlsym, dlvsym, dlinfo,
# dladdr), under the reference and under libniji's ld.so (NIJI_DIR: target/niji). SCRATCH must
# not exist. Prints a "glibc:" block, then a "niji:" block of probe.c's rows.
set -u
W=${1:?usage: run.sh SCRATCH NIJI_DIR}; N=${2:?usage: run.sh SCRATCH NIJI_DIR}
[ -e "$W" ] && { echo "run.sh: $W exists" >&2; exit 2; }
SRC=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$W/sub" || exit 2
W=$(cd "$W" && pwd); N=$(cd "$N" && pwd)
export LC_ALL=C
unset LD_LIBRARY_PATH LD_PRELOAD GLIBC_TUNABLES 2>/dev/null
cc -std=gnu17 -O1 -fPIC -shared -o "$W/lib.so" "$SRC/../gaps/lib.c" || exit 2
head -c 4096 /dev/zero >"$W/zero.so"
cc -std=gnu17 -O1 -fPIC -shared -Wl,-z,execstack -o "$W/xstack.so" "$SRC/../gaps/lib.c" || exit 2
cc -std=gnu17 -O1 -w -no-pie -o "$W/exec.bin" "$SRC/probe.c" -ldl || exit 2
cc -std=gnu17 -O1 -w -fPIE -pie -o "$W/pie.bin" "$SRC/probe.c" -ldl || exit 2
cc -std=gnu17 -O1 -w -o "$W/probe" "$SRC/probe.c" -ldl || exit 2
echo "glibc:"; "$W/probe" "$W"
echo "niji:"; env LD_LIBRARY_PATH="$N" "$N/ld-linux-x86-64.so.2" "$W/probe" "$W"
