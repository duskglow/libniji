#!/bin/sh
# Where the per-call instructions of strtol("12345", 10) and strtoul("0x1f3a7", 16) go in the
# libniji build at the role tree (static, bench link line): perf samples of user instructions by
# symbol, then the annotated hottest lines of the export.
set -eu
tree=$HOME/w/s1
w=$HOME/work/STRTOL-ON-READ-INTEGER/prof
mkdir -p "$w"
cd "$w"
printf '%s\n' '#include <stdlib.h>' \
 'static long (*volatile l)(const char *, char **, int) = strtol;' \
 'static unsigned long (*volatile u)(const char *, char **, int) = strtoul;' \
 'volatile long sink;' \
 'int main(int c, char **v) { long a = 0; for (long i = 0; i < 2000000; i++) a += v[1][0] == 108 ? l("12345", 0, 10) : (long)u("0x1f3a7", 0, 16); sink = a; return 0; }' > p.c
cc -O2 -fno-builtin -static -nostdlib "$tree/target/niji/niji-crt1.o" -I "$tree/include" p.c "$tree/target/niji/libc.a" -lgcc -o p.niji
for m in l u; do
    echo "== mode $m: symbols"
    perf stat -e instructions:u -x, ./p.niji $m 2>&1 | cut -d, -f1,3
    perf record -q -e instructions:u -c 20011 -o $m.data ./p.niji $m
    perf report -q -i $m.data --stdio --sort sym 2>/dev/null | head -12
    echo "== mode $m: hottest lines"
    sym=$(perf report -q -i $m.data --stdio --sort sym 2>/dev/null | head -1 | awk '{print $NF}')
    perf annotate -q -i $m.data --stdio -s "$sym" 2>/dev/null | awk '$1+0 >= 1.5' | head -40
done
echo done
