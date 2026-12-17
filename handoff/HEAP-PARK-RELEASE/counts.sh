#!/bin/sh
# Counts of the large-block keeper and thread churn: base (built earlier into $W/base), head (built
# here from the role tree) and glibc, n rounds back to back on NUMA node 0, then median [min-max].
#   counts.sh [n]   (default 5); large.c's modes: hot (1 MiB pair), churn (create+join), burst (kB kept)
# Run as a jobrun --script job on the role; $ROLE names the role tree, $W the work directory.
set -eu
. "$HOME/.cargo/env"
T=$HOME/w/${ROLE:?}
W=${W:?}
n=${1:-5}
cd "$T"
grep -E '^(head|merge_base|dirty)=' .synced
cargo xtask so
rm -rf "${W:?}/head" && mkdir -p "$W/head"
cp target/niji/ld-linux-x86-64.so.2 target/niji/libc.so.6 "$W/head/"
grep -E '^(head|dirty)=' .synced >"$W/head/synced"
gcc -O2 -pthread "$T/handoff/HEAP-PARK-RELEASE/large.c" -o "$W/large"
# Copied libraries not yet written back count as Private_Dirty in the processes that map them.
sync "$W"/base/* "$W"/head/*
for v in base head; do echo "$v: $(tr '\n' ' ' <"$W/$v/synced")"; done
pin="numactl --cpunodebind=0 --membind=0"
$pin true 2>/dev/null || pin="taskset -c 0"
: >"$W/raw.tsv"
i=1
while [ "$i" -le "$n" ]; do
    for v in base head glibc; do
        if [ "$v" = glibc ]; then run=""; else run="$W/$v/ld-linux-x86-64.so.2 --library-path $W/$v"; fi
        for m in "hot 200000" "churn 2000" "burst"; do
            # shellcheck disable=SC2086
            printf '%s\t%s\n' "$v" "$($pin $run "$W/large" $m)" >>"$W/raw.tsv"
        done
    done
    i=$((i + 1))
done
python3 -I "$T/handoff/HEAP-PARK-RELEASE/summary.py" "$W/raw.tsv"
