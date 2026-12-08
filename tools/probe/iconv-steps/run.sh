#!/bin/sh
# run.sh NIJI WORK: the stateful iconv proof table (spec/encoding/iconv-stateful.md).
# NIJI is a `cargo xtask so` output directory (target/niji); WORK an empty scratch directory.
# Builds the step probe against the installed C library and against NIJI's libc.a, writes the case
# lists, runs both and prints, per list, how many case lines differ; cmp.py shows the first
# differing call of each.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
T=$1
W=$2
cd "$W"
cc -O1 -o steps_ref "$here/steps.c"
cc -std=c17 -O1 -static -nostdlib -fno-builtin -I "$T/include" "$T/niji-crt1.o" "$here/steps.c" \
    "$T/libc.a" -lgcc -o steps_niji
python3 -I "$here/cases_edge.py" > cases1.txt
python3 -I "$here/cases_bytes.py" > cases2.txt
python3 -I "$here/cases_sweep.py" > cases3.txt
python3 -I "$here/cases_surrogates.py" > cases5.txt
for t in 1 2 3 4 5; do
    if [ "$t" = 4 ]; then
        python3 -I "$here/back.py" r-3.txt > cases4.txt
    fi
    ./steps_ref < "cases$t.txt" > "r-$t.txt"
    ./steps_niji < "cases$t.txt" > "n-$t.txt"
    echo "cases$t lines $(wc -l < "cases$t.txt") differ $(diff "r-$t.txt" "n-$t.txt" | grep -c '^<' || true)"
    python3 -I "$here/cmp.py" "r-$t.txt" "n-$t.txt" 10
done
