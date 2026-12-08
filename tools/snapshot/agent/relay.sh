#!/bin/sh
# Snapshot step relay (agent class: runs where the driver runs, which reaches every host class). Copies the role
# kit's tree.tgz, products.tgz, .debs and source package to the skylake-sp and zen1 kits (payload first, each .sha
# file last, so a reader that finds a .sha file finds complete data), checks every sha256 on the receiving host and
# unpacks the tree with the products into <kit>/tree. Inputs: SNAP_SSH_<CLASS> and SNAP_KIT_<CLASS> (the driver's
# peer variables).
set -u
R=$SNAP_SSH_ROLE
RK=$SNAP_KIT_ROLE
q() { printf "'%s'" "$(printf %s "$1" | sed "s/'/'\\\\''/g")"; }
ssh -o BatchMode=yes "$R" "cd $(q "$RK") && sha256sum -c tree.sha products.sha && cd debs && sha256sum -c ../debs.sha" \
    < /dev/null > /dev/null || { echo "relay: the role kit's artefacts do not match their sha files"; exit 1; }
bad=0
for d in "$SNAP_SSH_SKYLAKE_SP|$SNAP_KIT_SKYLAKE_SP" "$SNAP_SSH_ZEN1|$SNAP_KIT_ZEN1"; do
    H=${d%%|*}
    K=${d#*|}
    echo "=== relay to $K"
    ssh -o BatchMode=yes "$H" "mkdir -p $(q "$K") && cd $(q "$K") && rm -rf debs tree tree.sha products.sha debs.sha" \
        < /dev/null || { bad=1; continue; }
    ssh -o BatchMode=yes "$R" "cd $(q "$RK") && tar cf - tree.tgz products.tgz products-so.sha debs/system/*.deb debs/coexist/*.deb debs/source/*" \
        < /dev/null | ssh -o BatchMode=yes "$H" "cd $(q "$K") && tar xf -" || { echo "relay: copy to $K FAILED"; bad=1; continue; }
    for f in tree.sha products.sha debs.sha; do
        dir=.
        [ "$f" = debs.sha ] && dir=debs    # debs.sha names system/... and coexist/... under debs/
        ssh -o BatchMode=yes "$R" "cat $(q "$RK/$f")" < /dev/null |
            ssh -o BatchMode=yes "$H" "cd $(q "$K") && cat > $f.part && (cd $dir && sha256sum -c $(q "$K/$f.part") > /dev/null) && mv $f.part $f" ||
            { echo "relay: $f does not check on $K"; bad=1; }
    done
    ssh -o BatchMode=yes "$H" "cd $(q "$K") && mkdir tree && tar xzf tree.tgz -C tree && tar xzf products.tgz -C tree && cat products-so.sha && (cd tree && sha256sum -c ../products-so.sha)" \
        < /dev/null || { echo "relay: unpacking on $K FAILED"; bad=1; }
done
echo "RELAY: RESULT bad=$bad"
exit $bad
