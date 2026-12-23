#!/bin/sh
# The snapshot kit's source.sh (steps.toml step "source"; copy it into the role kit beside debs.sh): libniji's
# Debian source package of the snapshot's head (tools/deb/source.sh) from the role tree, with the inputs debs.sh
# packages the .debs with, into {kit}/debs/source, so tools/deb/stage-release.sh can attach the .dsc and its
# tarballs next to the .debs. Two runs must give the same three files (the source package is deterministic for
# a commit); the second run's sha256 lines are compared with the first's.
set -u
cd "$SNAP_ROLE" || exit 2
export NIJI_DEB_COMMIT="$SNAP_HEAD" SOURCE_DATE_EPOCH="$SNAP_EPOCH" NIJI_DEB_SERIAL="$SNAP_SERIAL_N"
W=$SNAP_KIT/debs/source
W1=$SNAP_KIT/debs/source-work-1
W2=$SNAP_KIT/debs/source-work-2
bad=0
mkdir -p "$SNAP_KIT/debs"
rm -rf "$W" "$W-again" "$W1" "$W2" "$W1.log" "$W2.log"
sh tools/deb/source.sh --out "$W" --work "$W1" > "$W1.log" 2>&1 &
p1=$!
sh tools/deb/source.sh --out "$W-again" --work "$W2" > "$W2.log" 2>&1 &
p2=$!
wait "$p1" || bad=1
wait "$p2" || bad=1
cat "$W1.log" "$W2.log"
a=$(cd "$W" && sha256sum -- * 2>/dev/null)
b=$(cd "$W-again" && sha256sum -- * 2>/dev/null)
[ -n "$a" ] && [ "$a" = "$b" ] || { echo "source: the two runs differ"; bad=1; }
printf '%s\n' "$a"
rm -rf "$W-again" "$W1" "$W2" "$W1.log" "$W2.log"
echo "SOURCE: RESULT bad=$bad"   # a result line (validate.py DEFAULT_RESULTS): the rule bad == 0 reads it
[ "$bad" = 0 ]
