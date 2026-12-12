#!/bin/bash
# EBC-PHASE-ATTRIBUTE-4: exact per-function user-instruction trace (ptrace single-step) of the dynamic empty main,
# full-profile products of next 4cc39ea72 (base) and the branch (head), built by EBC-PHASE-ATTRIBUTE-3's counts job.
# Program linked as hot_text_products' dyn_link does; environment LD_LIBRARY_PATH only, ASLR off.
set -e
W=~/work/EBC-PHASE-ATTRIBUTE-4
P3=~/work/EBC-PHASE-ATTRIBUTE-3
K=~/w/sh3/handoff/LD-LOOKUP-RETHINK/kit
mkdir -p "$W/out"
cc -O2 -o "$W/sstep" "$K/sstep.c"
printf 'int main(void) { return 0; }\n' > "$W/empty.c"
for side in base head; do
    P=$P3/$side/target/niji
    lib=/tmp/niji-epa4-$side
    rm -rf "$lib"; mkdir -p "$lib"
    cp "$P/ld-linux-x86-64.so.2" "$P/libc.so.6" "$lib/"
    sha256sum "$lib/ld-linux-x86-64.so.2" "$lib/libc.so.6"
    cc -std=gnu17 -O1 -nostdlib -fno-builtin -fPIE -pie "-Wl,--dynamic-linker=$lib/ld-linux-x86-64.so.2" \
        "$P/niji-crt1.o" "$(cc -print-file-name=crtbeginS.o)" "$W/empty.c" "$P/libc_nonshared.a" \
        "$lib/libc.so.6" "$lib/ld-linux-x86-64.so.2" -lgcc "$(cc -print-file-name=crtendS.o)" -o "$lib/empty_dyn"
    for i in 1 2; do
        s=$(cd / && env -i setarch -R "$W/sstep" "$lib/tr-$i" -L "$lib" "$lib/empty_dyn")
        echo "$side trace $i: $s"
    done
    cmp "$lib/tr-1.seq" "$lib/tr-2.seq" && echo "$side: two traces identical"
    python3 -I "$K/attr.py" "$lib/tr-1" "$W/out/$side.json"
    cp "$lib/tr-1.maps" "$W/out/$side.maps"
    cp "$lib/tr-1.seq" "$W/out/$side.seq"
done
for kind in obj self incl inl line pair; do
    python3 -I "$K/diff.py" "$W/out/base.json" "$W/out/head.json" 1 $kind 60 > "$W/out/d-$kind.txt"
done
echo "done: $W/out"
