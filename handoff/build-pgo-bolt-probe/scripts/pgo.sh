#!/bin/bash
# BUILD-PGO-BOLT-PROBE phase 1b: instrumented libc.so.6 (left by the instr build, which stopped at libresolv.so.2)
# with the base ld.so and libm; training on the workload set; two PGO builds in parallel (role tree and a RAM copy).
set -u
W=$HOME/work/BUILD-PGO-BOLT-PROBE
R=$HOME/w/r3
T=/dev/shm/claude/BUILD-PGO-BOLT-PROBE/r3p
. "$HOME/.cargo/env"
PROFDATA=$HOME/.rustup/toolchains/nightly-2026-10-04-x86_64-unknown-linux-gnu/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-profdata
rm -rf "$W/instr"; cp -a "$W/base" "$W/instr"; cp "$R/target/niji/libc.so.6" "$W/instr/libc.so.6" || exit 1
nm -D "$W/instr/libc.so.6" | grep -c __llvm_profile | sed 's/^/instr profile symbols: /'
K=$HOME/wl/kit/611a2680af409f3011782b88cc94419b089e8a84-release-dyn
OLD=$HOME/wl/products/611a2680af409f3011782b88cc94419b089e8a84-release-dyn
rm -rf "$W/kit"; mkdir -p "$W/kit" "$W/v"; cp -a "$K/bin" "$W/kit/bin"
CUR=$(python3 -c "import sys; o,w=sys.argv[1],sys.argv[2]; print(w+'/v/'+'c'*(len(o)-len(w)-3))" "$OLD" "$W")
python3 -c "
import sys
old,new=sys.argv[1].encode(),sys.argv[2].encode()
assert len(old)==len(new)
for f in sys.argv[3:]:
    b=open(f,'rb').read(); assert b.count(old)>=1, f
    open(f,'wb').write(b.replace(old,new))
" "$OLD" "$CUR" "$W"/kit/bin/*
ln -sfn "$W/instr" "$CUR"
rm -rf "$W/raw"; mkdir -p "$W/raw"
. "$R/validation/wl_workloads.sh"
s=$(date +%s)
for d in "${WL_DEFS[@]}"; do
    n=${d%%|*}; c=${d#*|}
    (cd "$HOME/wl/work" && LLVM_PROFILE_FILE="$W/raw/kit-%4m.profraw" sh -c "${c//@/$W/kit/bin}" > /dev/null 2> "$W/train-$n.err")
    echo "train $n rc=$? files=$(ls "$W/raw" | wc -l)"
done
echo "STEP train secs=$(( $(date +%s) - s ))"
du -sh "$W/raw"
s=$(date +%s)
"$PROFDATA" merge -o "$W/libc.profdata" "$W"/raw/*.profraw || exit 1
echo "STEP merge secs=$(( $(date +%s) - s ))"
"$PROFDATA" show "$W/libc.profdata" | tail -4
ls -l "$W/libc.profdata"; sha256sum "$W/libc.profdata"
mkdir -p "$T"; rsync -a --delete --exclude /target "$R/" "$T/" || exit 1
rm -rf "$R/target/product" "$R/target/niji"
pgo() { cd "$1" && s=$(date +%s) && NIJI_FULL_PROFILE=1 RUSTFLAGS="-Cprofile-use=$W/libc.profdata" cargo xtask so > "$W/$2-so.log" 2>&1; echo "STEP $2 rc=$? secs=$(( $(date +%s) - s ))"; }
pgo "$R" pgo1 &
pgo "$T" pgo2 &
wait
rm -rf "$W/pgo1" "$W/pgo2"; cp -a "$R/target/niji" "$W/pgo1"; cp -a "$T/target/niji" "$W/pgo2"; rm -rf "$T/target"
grep -i -E "warning: .*profile|function control flow change|no profile data" "$W/pgo1-so.log" | sort | uniq -c | sort -rn | head -5
for f in libc.so.6 ld-linux-x86-64.so.2 libc.a libm.so.6; do
    cmp -s "$W/pgo1/$f" "$W/pgo2/$f" && echo "REPRO same $f" || echo "REPRO DIFF $f"
done
for f in libc.so.6 ld-linux-x86-64.so.2 libc.a; do echo "SIZE $f base=$(stat -c %s "$W/base/$f") pgo=$(stat -c %s "$W/pgo1/$f")"; done
for f in libc.so.6 ld-linux-x86-64.so.2; do echo "TEXT $f base=$(size -A "$W/base/$f" | awk '$1==".text"{print $2}') pgo=$(size -A "$W/pgo1/$f" | awk '$1==".text"{print $2}')"; done
echo DONE
