#!/bin/sh
# FORKMT-PROBE-PARKED: `page_faults relay forkmt-parent` and `forkmt`, $1 runs per data pad (default 200), idle and
# with $2 busy loops (default 8) in this job's cgroup, on the probes init_data_clusters_hold_at_every_text_phase
# links (its dirs kept by an edit of the test in a RAM copy of the tree; the tree is not written). Every run must read the exact bound of
# hot_text_bounds.tsv (FORK_MT_PARENT_BOUND, FORK_MT_BOUND); else LOADED-MISMATCH and exit 1.
# Run from the tree root after `cargo xtask so`.
set -eu
N=${1:-200}; L=${2:-8}
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
F=crates/products/tests/image/hot_text_products.rs
R=/dev/shm; [ -d /mnt/zram ] && [ -w /mnt/zram ] && R=/mnt/zram
OUT=$(mktemp -d "$R/forkmt-loaded.XXXXXX")
pids=""
cleanup() { [ -n "$pids" ] && kill $pids 2>/dev/null; rm -rf "$OUT"; }
trap cleanup EXIT INT TERM
# The keep edit goes in a copy of the tree (its target/ the tree's own, so the products are the ones built here):
# the tree itself is never written.
T=$OUT/tree; mkdir "$T"
tar -C . --exclude=./target --exclude=./.git -cf - . | tar -C "$T" -xf -
ln -s "$(pwd)/target" "$T/target"
awk 'BEGIN{s=0} /^fn init_data_clusters_hold_at_every_text_phase/{s=1} s==1 && /let _ = std::fs::remove_dir_all\(&base\);/{print "    // kept"; s=2; next} {print}' \
    "$F" > "$T/$F"
grep -q '// kept' "$T/$F" || { echo "loaded: keep edit not applied"; exit 2; }
(cd "$T" && TMPDIR=$OUT cargo test -q -p niji-products --test image -- --exact \
    hot_text_products::init_data_clusters_hold_at_every_text_phase --nocapture) > "$OUT/test.log" 2>&1 || true
grep -E 'data phase data .*forkmt' "$OUT/test.log" || true
B=$(ls -d "$OUT"/niji-data-phase-* | head -1)
[ -d "$B" ] && ls -d "$B"/data-* >/dev/null || { echo "loaded: no probe dirs"; tail -20 "$OUT/test.log"; exit 2; }
want() { sed -n "s/^$1\t=\{0,1\}\([0-9]*\)\t.*/\1/p" crates/core/tests/data/hot_text_bounds.tsv; }
WP=$(want FORK_MT_PARENT_BOUND); WC=$(want FORK_MT_BOUND)
[ -n "$WP" ] && [ -n "$WC" ] || { echo "loaded: bounds not found"; exit 2; }
bad=0
run() { # $1 label
    for d in "$B"/data-*; do
        for m in forkmt-parent forkmt; do
            w=$WP; [ $m = forkmt ] && w=$WC
            : > "$OUT/c"; i=0
            while [ $i -lt "$N" ]; do
                (cd / && setarch -R env -i LANG=en_US.UTF-8 "$d/page_faults" relay $m 2>&1 >/dev/null \
                    | sed -n 's/^minflt //p') >> "$OUT/c"
                i=$((i+1))
            done
            dist=$(sort -n "$OUT/c" | uniq -c | tr -s ' ' | tr '\n' ';')
            ok=$(grep -cx "$w" "$OUT/c" || true)
            echo "$1 $(basename "$d") $m: $ok/$N read $w; distribution:$dist"
            [ "$ok" -eq "$N" ] || { echo "LOADED-MISMATCH: $1 $(basename "$d") $m: $ok/$N read $w ($dist)"; bad=1; }
        done
    done
}
run idle
j=0; while [ $j -lt "$L" ]; do sh -c 'while :; do :; done' & pids="$pids $!"; j=$((j+1)); done
run "load$L"
exit $bad
