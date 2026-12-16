#!/bin/sh
# Build a scratch copy of the role's tree with THP requested on every heap mapping (emulates THP=always).
set -eu
D=/dev/shm/claude/MEM-FOOTPRINT-PLAN/thp
mkdir -p "$D"
rsync -a --delete --exclude /target "$HOME/w/s3/" "$D/"
python3 "$HOME/work/MEM-FOOTPRINT-PLAN/thp_patch.py" "$D/crates/boundary/src/heap.rs"
grep -n "scratch THP emulation" "$D/crates/boundary/src/heap.rs"
. "$HOME/.cargo/env"
cd "$D"
cargo xtask so
ls -la "$D/target/niji/libc.so.6"
