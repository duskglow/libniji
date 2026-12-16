#!/bin/sh
# Start-cost attribution: glibc vs libniji, dirty anonymous pages at the stop point.
set -u
W=$HOME/work/MEM-FOOTPRINT-PLAN
P=$HOME/w/s3/target/niji
cd "$W" || exit 1
gcc -O2 -o hello_dyn hello.c
gcc -O2 -static -o hello_st_glibc hello.c
cc -std=c17 -O1 -static -nostdlib -fno-builtin "$P/niji-crt1.o" hello.c "$P/libc.a" -lgcc -o hello_st_niji
LD="$P/ld-linux-x86-64.so.2 --library-path $P"
run() { echo "=== $1"; shift; python3 snap.py --seg -- "$@"; }
run "glibc sleep 30" /usr/bin/sleep 30
run "niji sleep 30" $LD /usr/bin/sleep 30
run "glibc true" /usr/bin/true
run "niji true" $LD /usr/bin/true
run "glibc hello dyn" ./hello_dyn
run "niji hello dyn" $LD ./hello_dyn
run "glibc hello static" ./hello_st_glibc
run "niji hello static" ./hello_st_niji
run "niji sleep 30 LANG=C" env -i LANG=C $LD /usr/bin/sleep 30
run "niji sleep 30 en_US" env -i LANG=en_US.UTF-8 $LD /usr/bin/sleep 30
run "glibc sleep 30 en_US" env -i LANG=en_US.UTF-8 /usr/bin/sleep 30
echo "=== env"; echo "LANG=${LANG:-} LC_ALL=${LC_ALL:-}"; uname -r
