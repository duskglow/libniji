#!/bin/sh
# Start cost and burst with the heap THP-backed (scratch build; emulates the system THP setting `always`).
set -u
W=$HOME/work/MEM-FOOTPRINT-PLAN
P=/dev/shm/claude/MEM-FOOTPRINT-PLAN/thp/target/niji
cd "$W" || exit 1
grep -c "scratch THP emulation" /dev/shm/claude/MEM-FOOTPRINT-PLAN/thp/crates/boundary/src/heap.rs
cat /sys/kernel/mm/transparent_hugepage/khugepaged/max_ptes_none
LD="$P/ld-linux-x86-64.so.2 --library-path $P"
run() { echo "=== $1"; shift; python3 snap.py --seg -- "$@"; }
run "niji-thp sleep 30" $LD /usr/bin/sleep 30
run "niji-thp true" $LD /usr/bin/true
run "niji-thp hello dyn" $LD ./hello_dyn
run "glibc hugetlb=1 sleep 30" env GLIBC_TUNABLES=glibc.malloc.hugetlb=1 /usr/bin/sleep 30
for args in "main 0 1 20000 trim" "main 32 5 20000" "thread 0 1 20000 trim"; do
  echo "=== niji-thp: burst $args"; $LD ./burst $args
  echo "=== glibc hugetlb=1: burst $args"; GLIBC_TUNABLES=glibc.malloc.hugetlb=1 ./burst $args
done
