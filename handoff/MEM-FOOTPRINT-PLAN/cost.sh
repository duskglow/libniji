#!/bin/sh
# Huge pages on/off on an allocator-heavy large heap; and the hot large-block path. perf stat, 3 runs each.
set -u
W=$HOME/work/MEM-FOOTPRINT-PLAN
P=$HOME/w/s3/target/niji
T=/dev/shm/claude/MEM-FOOTPRINT-PLAN/thp/target/niji
cd "$W" || exit 1
gcc -O2 -o churn churn.c
EV=instructions:u,cycles:u,cycles:k,dTLB-load-misses,dTLB-store-misses,page-faults
st() { echo "=== $1"; shift; perf stat -r 3 -x, -e $EV "$@" 2>&1 >/dev/null | awk -F, '{printf "  %-22s %14s  (+-%s)\n", $3, $1, $4}'; }
for w in "small 512 20000000" "small 64 20000000"; do
  st "niji (4K pages) churn $w" $P/ld-linux-x86-64.so.2 --library-path $P ./churn $w
  st "niji-thp churn $w" $T/ld-linux-x86-64.so.2 --library-path $T ./churn $w
  st "glibc churn $w" ./churn $w
  st "glibc hugetlb=1 churn $w" env GLIBC_TUNABLES=glibc.malloc.hugetlb=1 ./churn $w
done
for w in "large 1024 200000" "large 256 200000" "large 8192 20000"; do
  st "niji churn $w" $P/ld-linux-x86-64.so.2 --library-path $P ./churn $w
  st "glibc churn $w" ./churn $w
  st "glibc mmap_threshold=fixed churn $w" env GLIBC_TUNABLES=glibc.malloc.mmap_threshold=131072 ./churn $w
done
echo "=== syscalls, large 1024 x 1000"
strace -c -f -e trace=mmap,munmap,madvise,mremap $P/ld-linux-x86-64.so.2 --library-path $P ./churn large 1024 1000 2>&1 | tail -6
strace -c -f -e trace=mmap,munmap,madvise,mremap env GLIBC_TUNABLES=glibc.malloc.mmap_threshold=131072 ./churn large 1024 1000 2>&1 | tail -6
