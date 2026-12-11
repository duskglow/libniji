#!/bin/bash
# LAB-ONLY: timing driver, not needed to build or test libniji.
# rep_window.sh <out.tsv> <rounds> <name=binary>...: interleaved settings for tools/probe/rep_window.c.
# Per round every binary runs once per setting, in a rotating order. Settings: "rep" (the tunable at its minimum:
# rep stosb / rep movsb wherever the kernel can take it), "vec" (the tunable at 2^40: never), "def" (no tunable,
# the shipped per-class choice). Output: round binary setting mode place size ns.
out=$1; rounds=$2; shift 2
: > "$out"
cfg=(rep vec def)
for ((r = 0; r < rounds; r++)); do
  for mode in set copy; do
    if [ "$mode" = copy ]; then tun=glibc.cpu.x86_rep_movsb_threshold; lo=256; else tun=glibc.cpu.x86_rep_stosb_threshold; lo=1; fi
    for ((j = 0; j < ${#cfg[@]}; j++)); do
      c=${cfg[$(((j + r) % ${#cfg[@]}))]}
      case $c in rep) env="$tun=$lo" ;; vec) env="$tun=1099511627776" ;; def) env="" ;; esac
      for nb in "$@"; do
        name=${nb%%=*}; bin=${nb#*=}
        GLIBC_TUNABLES="$env" taskset -c "${SWEEP_CPU:-1}" "$bin" "$mode" | awk -v r=$r -v n=$name -v c=$c '{print r "\t" n "\t" c "\t" $0}' >> "$out"
      done
    done
  done
done
