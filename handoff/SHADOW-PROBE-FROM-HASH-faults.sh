#!/bin/bash
# SHADOW-PROBE-FROM-HASH fault table: `ls --version` page faults, base kit vs head kit.
# Layout sweep: ASLR off (setarch -R), ulimit -s = 262144 + 4*k KiB, k = 0..63. Above the kernel's 128 MiB
# minimum gap, each 4 KiB step moves mmap_base (and with it the thread pointer) by one page, so the thread
# pointer's registry hash walks through the slots. ASLR on: 12 runs at the default stack limit.
# Usage: faults.sh <base sha> <head sha>
set -u
B=$1
H=$2
# The run environment of wl_count.sh (LANG set: the start-up that maps the registry); FAULTS_ENV overrides.
read -r -a ENVSET <<< "${FAULTS_ENV-LANG=en_US.UTF-8 LC_CTYPE=C.UTF-8}"
# The kits come from the counts job (wl_count.sh . seq ls-lR) queued before this one: wait up to 6 h for them.
for _ in $(seq 360); do
    [ -x "$HOME/wl/kit/$B-release-dyn/bin/ls" ] && [ -x "$HOME/wl/kit/$H-release-dyn/bin/ls" ] && break
    sleep 60
done
tmp=$(mktemp)
one() { # <kit> <stack KiB> <off|on>: prints the page-fault count of one run
    local kit=$1 s=$2 r=$3
    if [ "$r" = off ]; then
        (ulimit -s "$s" && env -i HOME=/ PATH=/usr/bin:/bin "${ENVSET[@]}" setarch -R perf stat -x, -e page-faults "$kit/bin/ls" --version >/dev/null 2>"$tmp")
    else
        (ulimit -s "$s" && env -i HOME=/ PATH=/usr/bin:/bin "${ENVSET[@]}" perf stat -x, -e page-faults "$kit/bin/ls" --version >/dev/null 2>"$tmp")
    fi
    cut -d, -f1 "$tmp" | grep -E '^[0-9]+$' | tail -1
}
stats() {
    tr ' ' '\n' | grep -E '^[0-9]+$' | sort -n | awk '{a[NR]=$1} END {print "min", a[1], "median", a[int((NR+1)/2)], "max", a[NR], "n", NR}'
}
for v in "base:$B" "head:$H"; do
    n=${v%%:*}
    kit=$HOME/wl/kit/${v#*:}-release-dyn
    [ -x "$kit/bin/ls" ] || { echo "no kit: $kit"; exit 2; }
    "$kit/bin/ls" --version | head -1
    line=""
    for k in $(seq 0 63); do line="$line $(one "$kit" $((262144 + 4 * k)) off)"; done
    echo "$n sweep (setarch -R, ulimit -s 262144+4k KiB, k=0..63):$line"
    echo "$n sweep stats: $(echo "$line" | stats)"
    line=""
    for i in $(seq 12); do line="$line $(one "$kit" 8192 on)"; done
    echo "$n ASLR on, 12 runs:$line"
    echo "$n ASLR on stats: $(echo "$line" | stats)"
done
rm -f "$tmp"
