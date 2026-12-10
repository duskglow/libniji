#!/bin/sh
# EFFICIENT-BY-CONSTRUCTION prototype counts (job efficient-by-construction-counts-<n>, run on the role's host).
# 1. libniji at the synced head (the role tree, `cargo xtask so`);
# 2. the same tree plus p1-cursor-engine.patch and p4-const-literals.patch in a RAM copy, built the same way, and its numeric and scanf tests;
# 3. every entry point the patch touches checked against the reference library on edge inputs (count.c check);
# 4. instructions per call (count.c), reference dynamic and static, head, prototype; 3 runs each, interleaved;
#    medians and spreads by table.py.
# Exit status: 1 when a test fails or a check differs (after the counts are printed).
set -eu
. "$HOME/.cargo/env"
# The shipped profile (fat LTO), as every house benchmark uses (docs/architecture.md: bench refuses fast products).
export NIJI_FULL_PROFILE=1
ROLE="$HOME/w/sh4"
PROTO="$ROLE/handoff/efficient-by-construction/proto"
W="/mnt/zram/claude/EFFICIENT-BY-CONSTRUCTION/p14-release"
mkdir -p "$W/src" "$W/bin"
bad=0
sha256sum "$PROTO/p1-cursor-engine.patch" "$PROTO/p4-const-literals.patch" "$PROTO/count.c"
echo "== base products (role tree = the head)"
(cd "$ROLE" && cargo xtask so)
echo "== prototype tree"
rsync -a --delete --exclude /target --exclude /.synced "$ROLE/" "$W/src/"
(cd "$W/src" && patch -p1 --forward --quiet < "$PROTO/p1-cursor-engine.patch")
(cd "$W/src" && patch -p1 --forward --quiet < "$PROTO/p4-const-literals.patch")
(cd "$W/src" && cargo xtask so)
echo "== prototype tests"
for t in "-p niji --lib num::parse" "-p niji --test s08_numeric_clauses" "-p niji --test scanf_engine" \
         "-p niji-legacy --lib" "-p niji-boundary --test s08_numeric_symbols" "-p niji-boundary --test s12_stdio_symbols"; do
    # shellcheck disable=SC2086 # the words of $t are cargo arguments
    if (cd "$W/src" && cargo test -q $t >"$W/test.log" 2>&1); then
        echo "test ok: $t ($(grep -c '^test result: ok' "$W/test.log") result lines)"
    else
        echo "TEST FAILED: $t"; tail -n 30 "$W/test.log"; bad=1
    fi
done
echo "== harness builds"
NB="$ROLE/target/niji"
NP="$W/src/target/niji"
cc -O2 -fno-builtin "$PROTO/count.c" -o "$W/bin/ref-dyn"
cc -O2 -fno-builtin -static "$PROTO/count.c" -o "$W/bin/ref-static"
cc -std=c17 -O2 -fno-builtin -static -nostdlib "$NB/niji-crt1.o" -I "$ROLE/include" "$PROTO/count.c" "$NB/libc.a" -lgcc -o "$W/bin/niji-head"
cc -std=c17 -O2 -fno-builtin -static -nostdlib "$NP/niji-crt1.o" -I "$W/src/include" "$PROTO/count.c" "$NP/libc.a" -lgcc -o "$W/bin/niji-proto"
echo "== check: value, end offset and errno against the reference"
"$W/bin/ref-dyn" check >"$W/check.ref"
for b in ref-static niji-head niji-proto; do
    "$W/bin/$b" check >"$W/check.$b"
    if cmp -s "$W/check.ref" "$W/check.$b"; then
        echo "check $b: identical to the reference ($(wc -l <"$W/check.ref") lines)"
    else
        echo "CHECK DIFFERS: $b ($(diff "$W/check.ref" "$W/check.$b" | grep -c '^<') lines)"
        diff "$W/check.ref" "$W/check.$b" | head -n 24 || true
        [ "$b" = niji-proto ] && bad=1
    fi
done
echo "== counts (user-space instructions per call; 3 runs each, interleaved)"
for r in 1 2 3; do
    for b in ref-dyn ref-static niji-head niji-proto; do
        "$W/bin/$b" >"$W/counts.$b.$r"
    done
done
python3 -I "$PROTO/table.py" "$W"
echo "== host: $(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2)"
exit "$bad"
