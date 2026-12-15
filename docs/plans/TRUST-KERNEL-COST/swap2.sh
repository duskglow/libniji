#!/bin/bash
# usage: swap2.sh <rounds> <combo>... ; combo dir C under $W/c/ holds ld-linux-x86-64.so.2 + libc.so.6
# builds a per-combo program (interp + rpath = combo dir), then perf stat -r 50, rounds interleaved
W=~/work/TKCB; rounds=$1; shift
for c in "$@"; do
  L=$W/c/$c; O=$W/p/$c; mkdir -p $O
  printf '#include <stdio.h>\nint main(void) { puts("hi"); return 0; }\n' > $O/a.c
  cc -O1 -fno-builtin -fno-stack-protector -fcf-protection=none -nostdlib -fPIE -pie -Wl,--no-as-needed -Wl,-rpath,$L \
    -Wl,--dynamic-linker=$L/ld-linux-x86-64.so.2 $W/crt/niji-crt1.o $O/a.c -o $O/a $L/libc.so.6 $L/ld-linux-x86-64.so.2 -lgcc || exit 1
  env LD_LIBRARY_PATH=$L $O/a | grep -q hi || { echo "$c: does not run"; exit 1; }
done
for round in $(seq 1 $rounds); do
  for c in "$@"; do
    L=$W/c/$c
    printf '%s r%s ' $c $round
    perf stat -x, -e instructions:u,instructions:k,page-faults -r 50 env LD_LIBRARY_PATH=$L $W/p/$c/a 2>&1 >/dev/null | cut -d, -f1,3 | tr '\n' ' '
    echo
  done
done
