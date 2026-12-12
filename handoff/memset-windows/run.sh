#!/bin/bash
# MEMSET-WINDOWS-4 timing: rep_window base (merge base) vs new (branch head), interleaved settings
# (rep / vec / def) per tools/probe/rep_window.sh. Usage: run.sh <name> <rounds>. Writes <name>.tsv and
# <name>.table in the kit dir.
set -eu
name=${1:?name}; rounds=${2:?rounds}
K=~/work/MEMSET-WINDOWS-4/kit
cd "$K"
sha1sum rep_window-base rep_window-head rep_window.sh rep_window_table.py
cat rep_window-base.synced rep_window-head.synced
grep -m1 "model name" /proc/cpuinfo
uptime
start=$(date +%s)
SWEEP_CPU=${SWEEP_CPU:-1} bash rep_window.sh "$K/$name.tsv" "$rounds" base="$K/rep_window-base" new="$K/rep_window-head"
echo "sweep seconds: $(( $(date +%s) - start ))"
uptime
wc -l "$K/$name.tsv"
if command -v python3 > /dev/null; then python3 rep_window_table.py "$K/$name.tsv" > "$K/$name.table"; wc -l "$K/$name.table"; fi
echo "== done $name"
