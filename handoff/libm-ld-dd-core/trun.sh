#!/bin/bash
# Timed row (booked host): stock vs libniji vs the dd prototype, both builds where the CPU has
# FMA, the SSE2 build only where it does not. Two rounds (A B A B) to show the spread.
cd "$(dirname "$0")" || exit 1
N=$PWD/niji   # ld.so, libc.so.6, libm.so.6, libdl.so.2 from target/niji
V="sse2"
grep -qw fma /proc/cpuinfo && V="fma sse2"
grep -m1 "model name" /proc/cpuinfo
uptime
for round in 1 2; do
  for v in $V; do
    echo "## round $round $v stock"; ./ldtime_$v || exit 1
    echo "## round $round $v niji"; $N/ld-linux-x86-64.so.2 --library-path $N ./ldtime_$v || exit 1
  done
done
uptime
