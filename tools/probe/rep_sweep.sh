#!/bin/bash
# rep_sweep.sh <binary> <copy|set> <rounds> <out.tsv>: interleaved threshold rounds (MEMCPY-CLASS-TABLE).
# Per round, every threshold runs the binary once, in a rotating order. Output: round thr mode place size ns.
# The tunable: glibc.cpu.x86_rep_movsb_threshold (copy) or glibc.cpu.x86_rep_stosb_threshold (set), the names of niji.cpu.*; "never" is 2^40.
bin=$1; mode=$2; rounds=$3; out=$4
if [ "$mode" = copy ]; then tun=glibc.cpu.x86_rep_movsb_threshold; else tun=glibc.cpu.x86_rep_stosb_threshold; fi
thr=(512 1280 2048 4096 1099511627776)
: > "$out"
for ((r = 0; r < rounds; r++)); do
  for ((j = 0; j < ${#thr[@]}; j++)); do
    t=${thr[$(((j + r) % ${#thr[@]}))]}
    GLIBC_TUNABLES="$tun=$t" taskset -c "${SWEEP_CPU:-1}" "$bin" "$mode" | awk -v r=$r -v t=$t '{print r "\t" t "\t" $0}' >> "$out"
  done
done
