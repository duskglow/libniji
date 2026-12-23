#!/bin/sh
# CONFIGURE-DIFF: what cdiff.sh does once every package has been configured: extract and diff, the one rerun of the
# packages whose difference may be a killed conftest, the final diff, and the kept probe files.
# Usage: after.sh <run dir> <parallel>   (environment from cdiff.sh: CDIFF_BASE, CDIFF_STAGE, TMPDIR)
#   CDIFF_PKG: the one-package runner (default pkg.sh beside this script; the tests give a recorded one).
# Outputs in the run dir, beside diff.tsv:
#   signals.tsv    every check whose conftest ended by a signal (exit status >= 128) on a side while its result
#                  differs between the sides, in a package with a diff.tsv row (signals.py)
#   rerun.list     those packages, configured once more on every side in <run>/rerun; never a second time
#   rerun.tsv      what became of each row of a rerun package: kept (the rerun still differs) or dropped
#   differing.tar  every differing package's pkgs/<pkg>/out/*.tar (and rerun/pkgs/<pkg>/out/*.tar), so a difference
#                  can be read after the RAM run dir is gone
set -u
H=$(cd "$(dirname "$0")" && pwd)
R=${1:?run dir}
J=${2:-8}
PKG=${CDIFF_PKG:-$H/pkg.sh}
if [ "${CDIFF_EXTRACTED:-0}" = 1 ]; then
    python3 "$H/extract.py" --missing "$R"
else
    python3 "$H/extract.py" "$R"
fi
python3 "$H/diff.py" "$R" > /dev/null
rm -rf "$R/rerun"
python3 "$H/signals.py" "$R" > "$R/rerun.list" || { echo "cdiff: signals.py failed"; exit 1; }
if [ -s "$R/rerun.list" ]; then
    mkdir -p "$R/rerun/pkgs" "$R/rerun/probes"
    sed 's/^/cdiff: rerun once (a conftest ended by a signal): /' "$R/rerun.list"
    xargs -P "$J" -L 1 sh "$PKG" "$R/rerun" < "$R/rerun.list" > "$R/rerun/pkgs.txt" 2>&1
    python3 "$H/extract.py" "$R/rerun" $(cut -d' ' -f1 "$R/rerun.list")
fi
python3 "$H/diff.py" "$R" --rerun
rm -f "$R/differing.tar"
tail -n +2 "$R/diff.tsv" | cut -f1 | sort -u | while read -r p; do
    for d in pkgs rerun/pkgs; do
        for t in "$R/$d/$p/out/"*.tar; do [ -f "$t" ] && echo "$d/$p/out/${t##*/}"; done
    done
done > "$R/differing.list"
tar -cf "$R/differing.tar" -C "$R" -T "$R/differing.list" || { echo "cdiff: differing.tar failed"; exit 1; }
echo "cdiff: kept $(wc -l < "$R/differing.list") probe tars of $(tail -n +2 "$R/diff.tsv" | cut -f1 | sort -u | wc -l) differing packages in differing.tar"
