#!/bin/bash
# PERF-PATTERN-AUDIT counts: build libniji's products in the role, link tailcost.c against the host C
# library (dynamic) and libniji's libc.a (static, the conformance link line), print both tables:
# instructions per call (twice, for determinism), then locked operations per call under candidate raw
# event codes (AMD Retired Lock Instructions, event 0x25, one unit mask each; the calibration row, one
# locked add per call, says which mask counts them).
set -eu
. "${CARGO_ENV:?set CARGO_ENV to the cargo env file}"
w=${KIT_DIR:?set KIT_DIR to the directory holding tailcost.c}
cd "${TREE:?set TREE to the libniji tree}"
cargo xtask so
n=target/niji
cc -std=gnu17 -O1 -fno-builtin -o "$w/tc-glibc" "$w/tailcost.c"
cc -std=gnu17 -O1 -static -nostdlib -fno-builtin -Wl,--gc-sections -o "$w/tc-niji" \
    "$n/niji-crt1.o" "$w/tailcost.c" "$n/libc.a" -lgcc
echo "== cpu: $(grep -m1 'model name' /proc/cpuinfo)"
for r in 1 2; do
    echo "== glibc run $r"
    "$w/tc-glibc"
    echo "== niji run $r"
    "$w/tc-niji"
done
for e in 0125 0225 0425 0825; do
    echo "== glibc raw $e"
    TC_RAW=$e "$w/tc-glibc" || echo "raw $e unavailable"
    echo "== niji raw $e"
    TC_RAW=$e "$w/tc-niji" || echo "raw $e unavailable"
done
