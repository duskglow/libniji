#!/bin/sh
# STDIO-ENGINE-DESIGN-ANALYSIS counted probe. Usage: run_counts.sh <role tree> <work dir>
# Builds stdio_family.c like `cargo xtask bench` does (libniji: -static -nostdlib crt1 libc.a
# -lgcc; host: dynamic), runs each build 3 times with CBENCH_COUNTERS=1, and writes the raw
# stderr of every run to <work dir>/{niji,host}.<n>.err.
set -eu
tree=$1
w=$2
cd "$w"
git -C "$tree" log -1 --format='tree head %H' 2>/dev/null || sed -n 's/^head=/tree head /p' "$tree/.synced"
sha256sum "$tree/target/niji/libc.a" "$tree/target/niji/niji-crt1.o"
cc --version | head -1
ldd --version | head -1
grep -m1 'model name' /proc/cpuinfo
CF="-std=gnu17 -O2 -fno-builtin -I $tree/bench/c"
cc $CF -static -nostdlib "$tree/target/niji/niji-crt1.o" -I "$tree/include" stdio_family.c "$tree/target/niji/libc.a" -lgcc -o probe.niji
cc $CF stdio_family.c -o probe.host
cc -O2 -fPIC -shared allocshim.c -o allocshim.so -ldl
for n in 1 2 3; do
    CBENCH_COUNTERS=1 ./probe.niji 2> niji.$n.err
    CBENCH_COUNTERS=1 LD_PRELOAD="$w/allocshim.so" ./probe.host 2> host.$n.err
done
echo done
