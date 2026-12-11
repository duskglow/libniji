#!/bin/bash
# runs on the booked timing host
cd ~/work/memcpy-class-table || exit 2
chmod +x rep_sweep_niji
grep -m1 "model name" /proc/cpuinfo > cpu.txt
grep -o -w -E "erms|fsrm|avx2|avx512f" /proc/cpuinfo | sort -u | tr '\n' ' ' >> cpu.txt
bash rep_sweep.sh ./rep_sweep_niji set 9 set.tsv
bash rep_sweep.sh ./rep_sweep_niji copy 9 copy.tsv
echo DONE > done.txt
