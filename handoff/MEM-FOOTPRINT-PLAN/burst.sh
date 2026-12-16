#!/bin/sh
# Growth that stays: burst then free, glibc vs libniji (dynamic, through the products' loader).
set -u
W=$HOME/work/MEM-FOOTPRINT-PLAN
P=${NIJI:-$HOME/w/s3/target/niji}
cd "$W" || exit 1
gcc -O2 -pthread -o burst burst.c
gcc -O2 -o single single.c
LD="$P/ld-linux-x86-64.so.2 --library-path $P"
both() { echo "=== glibc: $*"; ./"$@"; echo "=== niji: $*"; $LD ./"$@"; }
for args in "main 0 1 20000 trim" "main 0 5 20000" "main 32 1 20000 trim" "main 32 5 20000" \
            "thread 0 1 20000 trim" "threadexit 0 1 20000 trim" "thread 32 1 20000 trim" "main 0 1 200000 trim"; do
  both burst $args
done
echo "=== single shapes"
for impl in glibc niji; do
  for sz in 16 100 1000 4000 30000 100000 140000 300000 1048576 4194304 33554432; do
    for shape in one pin first; do
      n=$(( (8 << 20) / sz )); [ "$n" -gt 20000 ] && n=20000; [ "$n" -lt 1 ] && n=1
      if [ $impl = glibc ]; then printf 'glibc '; ./single $shape $sz $n; else printf 'niji  '; $LD ./single $shape $sz $n; fi
    done
  done
done
echo "=== glibc trim threshold by top block size (one block, then a pin below it freed last)"
for sz in 65536 131072 135168 196608 262144; do printf 'glibc '; ./single one $sz 1; printf 'niji  '; $LD ./single one $sz 1; done
