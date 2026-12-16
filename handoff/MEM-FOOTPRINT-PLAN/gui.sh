#!/bin/sh
# GUI-shaped process: glibc, libniji, libniji with THP-backed heap, glibc with its heap THP tunable.
set -u
W=$HOME/work/MEM-FOOTPRINT-PLAN
P=$HOME/w/s3/target/niji
T=/dev/shm/claude/MEM-FOOTPRINT-PLAN/thp/target/niji
cd "$W" || exit 1
gcc -O2 -pthread -o gui gui.c
grep -H . /sys/kernel/mm/transparent_hugepage/khugepaged/scan_sleep_millisecs /sys/kernel/mm/transparent_hugepage/khugepaged/pages_to_scan
for n in 1 8; do
  echo "=== glibc gui $n";   ./gui $n 0
  echo "=== niji gui $n";    $P/ld-linux-x86-64.so.2 --library-path $P ./gui $n 0
done
echo "=== niji gui 8 large=64KiB"; $P/ld-linux-x86-64.so.2 --library-path $P ./gui 8 0 64
echo "=== glibc gui 8 large=64KiB"; ./gui 8 0 64
echo "=== niji-thp gui 8 linger 120"; $T/ld-linux-x86-64.so.2 --library-path $T ./gui 8 120 &
echo "=== glibc hugetlb=1 gui 8 linger 120"; GLIBC_TUNABLES=glibc.malloc.hugetlb=1 ./gui 8 120 > glibc_thp_linger.txt
wait
cat glibc_thp_linger.txt
