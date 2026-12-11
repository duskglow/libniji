#!/bin/bash
# BUILD-PGO-BOLT-PROBE measurement: meas.sh TAG VARIANT...  (variants: directories $W/<v> holding libc.so.6,
# libm.so.6, ld-linux-x86-64.so.2). Deterministic columns only: instructions:u and page faults, ASLR off
# (setarch -R), every binary proved to start under the variant's loader (validation/loader_proof.c).
# Rows: variant kind name instructions faults  ->  $W/meas/TAG.tsv
set -u
W=$HOME/work/BUILD-PGO-BOLT-PROBE
R=$HOME/w/r3
tag=$1; shift
variants=("$@")
K=$HOME/wl/kit/611a2680af409f3011782b88cc94419b089e8a84-release-dyn
OLD=$HOME/wl/products/611a2680af409f3011782b88cc94419b089e8a84-release-dyn
CUR=$(python3 -c "import sys; o,w=sys.argv[1],sys.argv[2]; print(w+'/v/'+'e'*(len(o)-len(w)-3))" "$OLD" "$W")
if [ ! -d "$W/kitm/bin" ]; then
    mkdir -p "$W/kitm" "$W/v"; cp -a "$K/bin" "$W/kitm/bin"
    python3 -c "
import sys
old,new=sys.argv[1].encode(),sys.argv[2].encode()
assert len(old)==len(new)
for f in sys.argv[3:]:
    b=open(f,'rb').read(); assert b.count(old)>=1, f
    open(f,'wb').write(b.replace(old,new))
" "$OLD" "$CUR" "$W"/kitm/bin/*
fi
mkdir -p "$W/meas" "$W/pcwork"
out=$W/meas/$tag.tsv
: > "$out"
cc -O2 -o "$W/loader_proof" "$R/validation/loader_proof.c" || exit 1
# Per-call probe binaries, linked once against a dynamic layout whose final directory is $CUR.
if [ ! -x "$W/pc/pc-builtin" ]; then
    . "$R/validation/wl_lock.sh"
    rm -rf "$W/dynlink"; mkdir -p "$W/dynlink"
    wl_dyn_layout "$W/base" "$W/dynlink" "$CUR" || exit 1
    ln -sfn "$W/dynlink" "$CUR"
    mkdir -p "$W/pc"
    for s in builtin locale printf_loop strcmp qsort regex memset_sizes md5sum time_zone strstr_getline wctype; do
        WL_DYN_PRODUCTS=$CUR sh "$R/validation/wl_dyncc.sh" -O2 -Wl,-z,now -I"$R/validation/percall" -o "$W/pc/pc-$s" \
            "$R/validation/percall/harness.c" "$R/validation/percall/$s.c" -lm || echo "pc-$s: link failed"
    done
fi
. "$R/validation/wl_workloads.sh"
progs=$(ls "$W/kitm/bin")
cnt() { # file -> "instr faults"
    awk -F, '$3 ~ /^instructions/ { i = $1 } $3 ~ /^page-faults/ { f = $1 } END { print i, f }' "$1"
}
med() { sort -n | awk '{ a[NR] = $1 } END { print a[int((NR + 1) / 2)] }'; }
for v in "${variants[@]}"; do
    ln -sfn "$W/$v" "$CUR"
    for p in $progs; do
        "$W/loader_proof" "$W/$v/ld-linux-x86-64.so.2" "$W/kitm/bin/$p" --version > /dev/null || { echo "PROOF FAIL $v $p"; exit 1; }
    done
    for b in "$W"/pc/pc-*; do
        "$W/loader_proof" "$W/$v/ld-linux-x86-64.so.2" "$b" --list > /dev/null || { echo "PROOF FAIL $v $b"; exit 1; }
    done
    echo "proved $v"
    # 1. one start per program: --version, 5 runs, median
    for p in $progs; do
        : > "$W/meas/s.i"; : > "$W/meas/s.f"
        for r in 1 2 3 4 5; do
            env -i PATH=/usr/bin:/bin setarch -R perf stat -x, -o "$W/meas/p.txt" -e instructions:u,page-faults "$W/kitm/bin/$p" --version > /dev/null 2>&1
            read -r i f < <(cnt "$W/meas/p.txt"); echo "$i" >> "$W/meas/s.i"; echo "$f" >> "$W/meas/s.f"
        done
        printf '%s\tstart\t%s\t%s\t%s\n' "$v" "$p" "$(med < "$W/meas/s.i")" "$(med < "$W/meas/s.f")" >> "$out"
    done
    # 2. the workload set, 3 runs, median
    for d in "${WL_DEFS[@]}"; do
        n=${d%%|*}; c=${d#*|}
        : > "$W/meas/s.i"; : > "$W/meas/s.f"
        for r in 1 2 3; do
            (cd "$HOME/wl/work" && setarch -R perf stat -x, -o "$W/meas/p.txt" -e instructions:u,page-faults sh -c "${c//@/$W/kitm/bin}" 2>/dev/null | cat > /dev/null)
            read -r i f < <(cnt "$W/meas/p.txt"); echo "$i" >> "$W/meas/s.i"; echo "$f" >> "$W/meas/s.f"
        done
        printf '%s\twl\t%s\t%s\t%s\n' "$v" "$n" "$(med < "$W/meas/s.i")" "$(med < "$W/meas/s.f")" >> "$out"
    done
    # 3. per call: (I(N) - I(0)) / (N * per), medians of 3 runs each
    for b in "$W"/pc/pc-*; do
        "$b" --list | while read -r c calls per; do
            n=$(( 20000 / per )); [ $n -lt 100 ] && n=100
            LC_ALL=en_US.UTF-8 "$b" "$c" 0 "$W/pcwork" > /dev/null 2>&1 < /dev/null || { echo "case $c fails in $v"; continue; }
            for k in 0 $n; do
                : > "$W/meas/s.i"
                for r in 1 2 3; do
                    LC_ALL=en_US.UTF-8 setarch -R perf stat -x, -o "$W/meas/p.txt" -e instructions:u,page-faults "$b" "$c" $k "$W/pcwork" > /dev/null 2>&1 < /dev/null
                    read -r i f < <(cnt "$W/meas/p.txt"); echo "$i" >> "$W/meas/s.i"
                done
                eval "m$k=\$(med < \"\$W/meas/s.i\")"
            done
            pcv=$(awk -v a="$m0" -v b="$(eval echo \$m$n)" -v n="$n" -v per="$per" 'BEGIN { printf "%.2f", (b - a) / (n * per) }')
            printf '%s\tcall\t%s/%s\t%s\t0\n' "$v" "$(basename "$b")" "$c" "$pcv" >> "$out"
        done
    done
    echo "measured $v rows=$(grep -c "^$v	" "$out")"
done
echo DONE
