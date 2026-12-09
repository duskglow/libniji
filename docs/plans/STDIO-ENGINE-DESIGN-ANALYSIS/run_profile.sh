#!/bin/sh
# STDIO-ENGINE-DESIGN-ANALYSIS: where libniji's general printf / scanf / wide paths spend their
# instructions (libniji's own symbols only; the host library is not profiled). Usage:
# run_profile.sh <role tree> <work dir>
set -eu
tree=$1
w=$2
cd "$w"
cc -std=gnu17 -O2 -fno-builtin -static -nostdlib "$tree/target/niji/niji-crt1.o" -I "$tree/include" gen.c "$tree/target/niji/libc.a" -lgcc -o gen.niji
for k in 0 1 2 3; do
    perf record -q -e instructions:u -o prof.$k.data ./gen.niji $k >/dev/null 2>&1
    echo "== case $k"
    perf report -i prof.$k.data --stdio --no-children --sort symbol 2>/dev/null | grep -v '^#' | grep -v '^$' | head -14 | cut -c1-150
done
