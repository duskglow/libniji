#!/bin/sh
# run.sh SCRATCH NIJI_DIR - the DLOPEN-NAMETOOLONG matrix: dlopen of names past NAME_MAX and
# PATH_MAX, by path and through the search, under the reference and under libniji's ld.so
# (NIJI_DIR: target/niji). SCRATCH must not exist. Prints "== row", then a "glibc:" and a "niji:"
# line (probe.c's output). Each row is its own process (LD_LIBRARY_PATH is read at start).
set -u
W=${1:?usage: run.sh SCRATCH NIJI_DIR}; N=${2:?usage: run.sh SCRATCH NIJI_DIR}
[ -e "$W" ] && { echo "run.sh: $W exists" >&2; exit 2; }
SRC=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$W/d" "$W/empty" || exit 2
W=$(cd "$W" && pwd); N=$(cd "$N" && pwd)
cc -std=gnu17 -O1 -w -o "$W/probe" "$SRC/probe.c" -ldl || exit 2
LDSO="$N/ld-linux-x86-64.so.2"
export LC_ALL=C PROBE_DIR="$W"
unset LD_LIBRARY_PATH LD_PRELOAD GLIBC_TUNABLES 2>/dev/null
rep() { i=0; while [ "$i" -lt "$2" ]; do printf %s "$1"; i=$((i + 1)); done; }
SEG="/$(rep c 250)"
LONGDIR=$(rep "$SEG" 16)   # 4016 bytes, components of 250
row() { # row DESC LLP MODE PREFIX UNIT COUNT SUFFIX   (LLP "-": no LD_LIBRARY_PATH)
    d=$1; llp=$2; shift 2
    echo "== $d"
    if [ "$llp" = - ]; then
        printf 'glibc: '; env -u LD_LIBRARY_PATH "$W/probe" "$@"
        printf 'niji:  '; env LD_LIBRARY_PATH="$N" "$LDSO" "$W/probe" "$@"
    else
        printf 'glibc: '; env LD_LIBRARY_PATH="$W/empty:$llp" "$W/probe" "$@"
        printf 'niji:  '; env LD_LIBRARY_PATH="$N:$llp" "$LDSO" "$W/probe" "$@"
    fi
}
# A path of exactly LEN bytes: "$W/d/" + "b/"*k + "x.so" or "xx.so".
exact() { # exact DESC LEN
    rest=$(($2 - ${#W} - 3 - 4)); suf=x.so
    [ $((rest % 2)) -eq 1 ] && suf=xx.so
    row "$1" - now "$W/d/" b/ $((rest / 2)) "$suf"
}
row "1 path, last component 303 bytes" - now "$W/d/" a 300 .so
row "2 path, 4209+ bytes, short components" - now "$W/d/" b/ 2100 x.so
row "3 control: path, last component 253 bytes, missing" - now "$W/d/" a 250 .so
row "4 path, missing dir then 303-byte component" - now "$W/d/nodir/" a 300 .so
row "5 path, existing dir, 303-byte component, then more" - now "$W/d/" a 300 /x.so
row "6 path, 303-byte component, RTLD_NOLOAD" - noload "$W/d/" a 300 .so
row "7 bare 303 bytes, LD_LIBRARY_PATH dir" "$W/d" now "" a 300 .so
row "8 bare 303 bytes, default search" - now "" a 300 .so
row "9 bare 5003 bytes, default search" - now "" a 5000 .so
row "10 control: bare 253 bytes, default search" - now "" a 250 .so
row "11 bare 253 bytes, LD_LIBRARY_PATH dir + name past PATH_MAX" "$LONGDIR" now "" a 250 .so
row "12 bare 253 bytes, LD_LIBRARY_PATH long dir then short dir" "$LONGDIR:$W/d" now "" a 250 .so
row "13 bare 303 bytes, LD_LIBRARY_PATH, RTLD_NOLOAD" "$W/d" noload "" a 300 .so
exact "14 path of 4095 bytes, short components" 4095
exact "15 path of 4096 bytes, short components" 4096
row "16 bare 253 bytes, LD_LIBRARY_PATH dir with a 303-byte component then a dir" "$W/d/$(rep a 303):$W/d" now "" a 250 .so
row "17 bare 253 bytes, LD_LIBRARY_PATH dir then a dir with a 303-byte component" "$W/d:$W/d/$(rep a 303)" now "" a 250 .so
row "18 control: path, last component 253 bytes, missing, RTLD_NOLOAD" - noload "$W/d/" a 250 .so
