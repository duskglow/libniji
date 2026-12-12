#!/bin/bash
# EBC-PHASE-ATTRIBUTE-4 counts on the final head: full-profile products of a copy of the role (~/w/sh3, synced at the
# head) against next 4cc39ea72's (EBC-PHASE-ATTRIBUTE-3's base copy): the dynamic empty main row of
# hot_text_products on both sides, then exact ptrace single-step traces of that program, diffed per function.
set -e
. ~/.cargo/env
export NIJI_FULL_PROFILE=1
W=~/work/EBC-PHASE-ATTRIBUTE-4
B=~/work/EBC-PHASE-ATTRIBUTE-3/base
H=$W/head
K=~/w/sh3/handoff/LD-LOOKUP-RETHINK/kit
echo "role tree: $(head -1 ~/w/sh3/.sync-tree 2>/dev/null)"
rm -rf "$H"; mkdir -p "$H" "$W/final"
rsync -a --exclude target --exclude .git ~/w/sh3/ "$H/"
(cd "$H" && cargo xtask so > "$W/final/head-so.log" 2>&1)
for side in base head; do
    T=$B; [ $side = head ] && T=$H
    rm -f "$W/final/row-$side.txt"
    (cd "$T" && NIJI_SKIP_LOG=$W/final/row-$side.txt cargo test -q -p niji-products --test image -- --exact hot_text_products::init_dynamic_empty_main_stays_within_its_instruction_bound > "$W/final/row-$side.log" 2>&1) || echo "$side row: exit $?"
    grep -o 'ratio in 1/10000: [0-9]* user instructions' "$W/final/row-$side.txt" | sed "s/^/$side row: /"
done
cc -O2 -o "$W/sstep" "$K/sstep.c"
printf 'int main(void) { return 0; }\n' > "$W/empty.c"
for side in base head; do
    T=$B; [ $side = head ] && T=$H
    P=$T/target/niji
    lib=/tmp/niji-epa4f-$side
    rm -rf "$lib"; mkdir -p "$lib"
    cp "$P/ld-linux-x86-64.so.2" "$P/libc.so.6" "$lib/"
    sha256sum "$lib/ld-linux-x86-64.so.2" "$lib/libc.so.6"
    cc -std=gnu17 -O1 -nostdlib -fno-builtin -fPIE -pie "-Wl,--dynamic-linker=$lib/ld-linux-x86-64.so.2" \
        "$P/niji-crt1.o" "$(cc -print-file-name=crtbeginS.o)" "$W/empty.c" "$P/libc_nonshared.a" \
        "$lib/libc.so.6" "$lib/ld-linux-x86-64.so.2" -lgcc "$(cc -print-file-name=crtendS.o)" -o "$lib/empty_dyn"
    s=$(cd / && env -i setarch -R "$W/sstep" "$lib/tr" -L "$lib" "$lib/empty_dyn")
    echo "$side trace: $s"
    python3 -I "$K/attr.py" "$lib/tr" "$W/final/$side.json"
    readelf -lW "$P/libc.so.6" | grep -E ' LOAD .* RW '
    readelf -dW "$P/libc.so.6" | grep RELRSZ
    rm -rf "$lib"
done
for kind in obj self incl; do
    python3 -I "$K/diff.py" "$W/final/base.json" "$W/final/head.json" 1 $kind 20 > "$W/final/d-$kind.txt"
done
cat "$W/final/d-self.txt"
rm -rf "$H/target"
echo "done: $W/final"
