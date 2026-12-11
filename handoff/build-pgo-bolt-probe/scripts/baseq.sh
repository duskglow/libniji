#!/bin/bash
# BUILD-PGO-BOLT-PROBE: the base build again, in a RAM copy of the role tree, with every shared-object link also
# saved with relocations kept (cc-q); the copy whose loaded bytes equal the final libc.so.6 is BOLT's input. Then bolt.sh.
set -u
W=$HOME/work/BUILD-PGO-BOLT-PROBE
T=/dev/shm/claude/BUILD-PGO-BOLT-PROBE/r3q
. "$HOME/.cargo/env"
mkdir -p "$T"
rsync -a --delete --exclude /target "$HOME/w/r3/" "$T/" || exit 1
cd "$T" || exit 1
rm -rf "$W/q/base"
s=$(date +%s)
NIJI_FULL_PROFILE=1 QTAG=base CC="$W/cc-q" cargo xtask so > "$W/baseq-so.log" 2>&1
echo "STEP baseq-build rc=$? secs=$(( $(date +%s) - s ))"
tail -3 "$W/baseq-so.log"
for f in libc.so.6 ld-linux-x86-64.so.2 libc.a libm.so.6; do
    cmp -s "$T/target/niji/$f" "$W/base/$f" && echo "REPRO-DIR same $f" || echo "REPRO-DIR DIFF $f"
done
objcopy -O binary -j .text "$T/target/niji/libc.so.6" /dev/shm/claude/BUILD-PGO-BOLT-PROBE/final.text
pick=
for f in "$W"/q/base/.libc.so.6.tmp.* "$W"/q/base/libc.so.6.*; do
    [ -f "$f" ] || continue
    objcopy -O binary -j .text "$f" /dev/shm/claude/BUILD-PGO-BOLT-PROBE/cand.text 2>/dev/null || continue
    cmp -s /dev/shm/claude/BUILD-PGO-BOLT-PROBE/final.text /dev/shm/claude/BUILD-PGO-BOLT-PROBE/cand.text && pick=$f
done
echo "pick=$pick"
[ -n "$pick" ] || { ls -la "$W/q/base"; exit 1; }
rm -rf "$W/baseq"; cp -a "$W/base" "$W/baseq"; cp "$pick" "$W/baseq/libc.so.6"
rm -rf "$T/target"
SRC=baseq bash "$W/bolt.sh"
