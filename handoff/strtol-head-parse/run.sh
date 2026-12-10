#!/bin/sh
# STRTOL-HEAD-PARSE counts: build libniji in the role tree, build strto_rows.c like
# `cargo xtask bench` does (libniji static -nostdlib crt1 libc.a -lgcc; host dynamic), run the
# libniji build 3 times and the host build once with CBENCH_COUNTERS=1; print the ctr lines.
# Usage: run.sh <tag>
set -eu
tag=$1
tree=$HOME/w/${ROLE:?set ROLE to the role directory}
w=$HOME/work/STRTOL-HEAD-PARSE/$tag
mkdir -p "$w"
. "$HOME/.cargo/env"
cd "$tree"
sed -n 's/^head=/tree head /p' "$tree/.synced"
git -C "$tree" diff --stat 2>/dev/null | tail -1 || true
cargo xtask so
cd "$w"
cp "$HOME/work/STRTOL-HEAD-PARSE/strto_rows.c" .
sha256sum "$tree/target/niji/libc.a"
grep -m1 'model name' /proc/cpuinfo
CF="-std=gnu17 -O2 -fno-builtin -I $tree/bench/c"
cc $CF -static -nostdlib "$tree/target/niji/niji-crt1.o" -I "$tree/include" strto_rows.c "$tree/target/niji/libc.a" -lgcc -o probe.niji
cc $CF strto_rows.c -o probe.host
for n in 1 2 3; do
    CBENCH_COUNTERS=1 ./probe.niji 2> niji.$n.err
done
CBENCH_COUNTERS=1 ./probe.host 2> host.err
echo "== out niji vs host"
grep '^out' niji.1.err > out.niji
grep '^out' host.err > out.host
diff out.niji out.host && echo "outputs identical"
echo "== ctr: row, niji user-instr runs 1..3, host"
for r in $(awk -F'\t' '/^ctr/{print $2}' niji.1.err); do
    printf '%s' "$r"
    for n in 1 2 3; do awk -F'\t' -v r="$r" '$1=="ctr" && $2==r {printf "\t%s", $3}' niji.$n.err; done
    awk -F'\t' -v r="$r" '$1=="ctr" && $2==r {printf "\t%s", $3}' host.err
    printf '\n'
done
echo done
