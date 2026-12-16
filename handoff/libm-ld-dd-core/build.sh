#!/bin/sh
# Build the timing harness in three variants: FMA (gcc -mfma -mavx2, as the analysis), FMA with
# ruling 3's all-masked MXCSR check, and the SSE2 baseline (no FMA, no SSE4.1). Run from the
# directory holding ldtime.c, the scripts and ./proto (a copy of the prototype sources).
set -e
P=proto
python3 -I mk_sse2.py $P/protos.c $P/protos_sse2.c
gcc -O2 -mfma -mavx2 -I$P -c $P/protos.c -o protos_fma.o
gcc -O2 -I$P -c $P/protos_sse2.c -o protos_sse2.o
gcc -O2 -fno-builtin ldtime.c protos_fma.o -lm -ldl -o ldtime_fma
gcc -O2 -fno-builtin ldtime.c protos_sse2.o -lm -ldl -o ldtime_sse2
python3 -I mk_mask.py $P/protos.c $P/protos_fmamask.c
gcc -O2 -mfma -mavx2 -I$P -c $P/protos_fmamask.c -o protos_fmamask.o
gcc -O2 -fno-builtin ldtime.c protos_fmamask.o -lm -ldl -o ldtime_fmamask
echo built
