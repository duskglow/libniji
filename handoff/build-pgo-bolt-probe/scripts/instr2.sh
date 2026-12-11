#!/bin/bash
# BUILD-PGO-BOLT-PROBE phase 1c: the instrumented libc.so.6 with the profiling runtime linked in (the staticlib
# path leaves it out), libc group only; then pgo.sh (training, merge, two PGO builds).
set -u
W=$HOME/work/BUILD-PGO-BOLT-PROBE
R=$HOME/w/r3
. "$HOME/.cargo/env"
RT=$(ls "$HOME"/.rustup/toolchains/1.99.1-x86_64-unknown-linux-gnu/lib/rustlib/x86_64-unknown-linux-gnu/lib/libprofiler_builtins-*.rlib | head -1)
echo "runtime $RT"
printf '%s\n' '#!/bin/sh' 'for a; do [ "$a" = -shared ] && exec cc "$@" -Wl,--no-whole-archive -Wl,-u,__llvm_profile_runtime '"$RT"'; done' 'exec cc "$@"' > "$W/cc-p"
chmod +x "$W/cc-p"
cd "$R" || exit 1
s=$(date +%s)
CC="$W/cc-p" NIJI_FULL_PROFILE=1 NIJI_LAYOUT_TRACE=ungrouped RUSTFLAGS="-Cprofile-generate=$W/raw" "$R/target/debug/xtask" so --products libc > "$W/instr2-so.log" 2>&1
echo "STEP instr2 rc=$? secs=$(( $(date +%s) - s ))"
grep -E "^xtask so:|error" "$W/instr2-so.log" | cut -c1-300 | tail -3
nm -D "$R/target/niji/libc.so.6" | grep -E "llvm_profile" | head -3
nm "$R/target/niji/libc.so.6" | grep -c -E "T __llvm_profile_write_file|t __llvm_profile_write_file" | sed 's/^/write_file defined: /'
readelf -dW "$R/target/niji/libc.so.6" | grep -E "INIT_ARRAY"
bash "$W/pgo.sh"
