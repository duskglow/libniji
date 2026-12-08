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
bad=0
rm -rf "$W" "$W-again"
sh tools/deb/source.sh --out "$W" --work "$SNAP_KIT/debs/source-work" || bad=1
sh tools/deb/source.sh --out "$W-again" --work "$SNAP_KIT/debs/source-work" || bad=1
a=$(cd "$W" && sha256sum -- * 2>/dev/null)
b=$(cd "$W-again" && sha256sum -- * 2>/dev/null)
[ -n "$a" ] && [ "$a" = "$b" ] || { echo "source: the two runs differ"; bad=1; }
printf '%s\n' "$a"
rm -rf "$W-again" "$SNAP_KIT/debs/source-work"
echo "SOURCE: RESULT bad=$bad"   # a result line (validate.py DEFAULT_RESULTS): the rule bad == 0 reads it
[ "$bad" = 0 ]
