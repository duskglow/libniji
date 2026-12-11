#!/bin/bash
# BUILD-PGO-BOLT-PROBE phase 2b: BOLT 19 crashed instrumenting libc.so.6. (1) can it rewrite the library without a
# profile; (2) a sampled profile (perf record, no LBR on Zen 1: perf2bolt -nl) of the workload set; (3) optimise twice.
set -u
W=$HOME/work/BUILD-PGO-BOLT-PROBE
R=$HOME/w/r3
L=$W/bolt-root/usr/lib/llvm-19
LP="$W/bolt-root/usr/lib/x86_64-linux-gnu:$L/lib"
run() { "$W/bolt-root/usr/lib64/ld-linux-x86-64.so.2" --library-path "$LP" "$@"; }
IN=$W/baseq
O=$W/bolt-baseq
mkdir -p "$O/pd"
s=$(date +%s)
run "$L/bin/llvm-bolt" "$IN/libc.so.6" -o "$O/libc.plain.so" > "$O/plain.log" 2>&1
echo "STEP bolt-plain rc=$? secs=$(( $(date +%s) - s ))"; grep -E "BOLT-ERROR|Segmentation" "$O/plain.log" | head -3
K=$HOME/wl/kit/611a2680af409f3011782b88cc94419b089e8a84-release-dyn
OLD=$HOME/wl/products/611a2680af409f3011782b88cc94419b089e8a84-release-dyn
if [ ! -d "$W/kit2/bin" ]; then
    mkdir -p "$W/kit2"; cp -a "$K/bin" "$W/kit2/bin"
    CUR2=$(python3 -c "import sys; o,w=sys.argv[1],sys.argv[2]; print(w+'/v/'+'d'*(len(o)-len(w)-3))" "$OLD" "$W")
    python3 -c "
import sys
old,new=sys.argv[1].encode(),sys.argv[2].encode()
assert len(old)==len(new)
for f in sys.argv[3:]:
    b=open(f,'rb').read(); assert b.count(old)>=1, f
    open(f,'wb').write(b.replace(old,new))
" "$OLD" "$CUR2" "$W"/kit2/bin/*
    echo "$CUR2" > "$W/cur2.path"
fi
CUR2=$(cat "$W/cur2.path")
ln -sfn "$IN" "$CUR2"
. "$R/validation/wl_workloads.sh"
s=$(date +%s)
i=0
for d in "${WL_DEFS[@]}"; do
    n=${d%%|*}; c=${d#*|}; i=$((i + 1))
    (cd "$HOME/wl/work" && perf record -q -e cycles:u -c 200003 -o "$O/pd/$i.data" -- sh -c "${c//@/$W/kit2/bin}" > /dev/null 2> "$O/rec-$n.err")
    echo "rec $n rc=$? bytes=$(stat -c %s "$O/pd/$i.data" 2>/dev/null)"
done
echo "STEP bolt-record secs=$(( $(date +%s) - s ))"
s=$(date +%s)
for f in "$O"/pd/*.data; do
    run "$L/bin/perf2bolt" -nl -p "$f" -o "${f%.data}.fdata" "$IN/libc.so.6" > "${f%.data}.p2b.log" 2>&1 || echo "perf2bolt $f rc=$?"
done
run "$L/bin/merge-fdata" "$O"/pd/*.fdata > "$O/prof.fdata" 2> "$O/merge.err"
echo "STEP bolt-aggregate rc=$? secs=$(( $(date +%s) - s )) fdata=$(stat -c %s "$O/prof.fdata")"
grep -h "BOLT-INFO.*samples\|no samples\|BOLT-ERROR" "$O"/pd/1.p2b.log | head -3
sha256sum "$O/prof.fdata"
OPTS="-reorder-blocks=ext-tsp -reorder-functions=cdsort -split-functions -split-all-cold -split-eh -icf=1 -dyno-stats"
for k in 1 2; do
    s=$(date +%s)
    run "$L/bin/llvm-bolt" "$IN/libc.so.6" -o "$O/libc.bolt$k.so" -data="$O/prof.fdata" $OPTS > "$O/opt$k.log" 2>&1
    echo "STEP bolt-opt$k rc=$? secs=$(( $(date +%s) - s ))"
done
grep -E "have non-empty execution profile|BOLT-ERROR|Segmentation" "$O/opt1.log" | head -4
cmp -s "$O/libc.bolt1.so" "$O/libc.bolt2.so" && echo "REPRO same bolt libc.so.6" || echo "REPRO DIFF bolt libc.so.6"
run "$L/bin/llvm-bolt" "$IN/libc.so.6" -o "$O/libc.boltold.so" -data="$O/prof.fdata" $OPTS -use-old-text > "$O/optold.log" 2>&1
echo "STEP bolt-opt-oldtext rc=$?"
for v in bolt1 boltold; do
    [ -f "$O/libc.$v.so" ] || continue
    rm -rf "$W/$v"; cp -a "$W/base" "$W/$v"; cp "$O/libc.$v.so" "$W/$v/libc.so.6"
    echo "SIZE $v $(stat -c %s "$W/$v/libc.so.6") base $(stat -c %s "$W/base/libc.so.6")"
    readelf -lW "$W/$v/libc.so.6" | grep -c LOAD | sed "s/^/LOADS $v /"
done
echo DONE
