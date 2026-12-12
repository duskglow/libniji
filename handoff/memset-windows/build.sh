#!/bin/bash
# MEMSET-WINDOWS-4 timing kit, one side: build libniji in the role as synced and link rep_window statically
# against it. Usage: build.sh base|head. The probe source is the head's copy, staged in the kit dir.
set -eu
side=${1:?side}
. ~/.cargo/env
K=~/work/MEMSET-WINDOWS-4/kit
T=~/w/s4
mkdir -p "$K"
echo "== $side: role .synced"
grep -E '^(head|tree|content_tree|merge_base)=' "$T/.synced"
cd "$T"
cargo xtask so
gcc -std=gnu17 -O2 -fno-builtin -static -nostdlib -I "$T/include" "$T/target/niji/niji-crt1.o" \
    "$K/rep_window.c" "$T/target/niji/libc.a" -lgcc -o "$K/rep_window-$side"
grep -E '^(head|content_tree)=' "$T/.synced" > "$K/rep_window-$side.synced"
sha1sum "$K/rep_window-$side"
echo "== one process, set, default setting (smoke)"
time taskset -c 1 "$K/rep_window-$side" set | head -3
echo "== built $side"
