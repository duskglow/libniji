# PLANTS-COPY-RESET-OUTPUTS: handoff (shift 3, hand-back)

Branch task/plants-copy-reset-outputs. Code head 48c3a674b (later commits are prose: plants results, D-X.200, this note,
the report). Role keke:~/w/r1. Brief: a plant never sees files an earlier plant's command wrote (team finding #29).

## What it does (decision D-X.200; design in the module doc of xtask/src/plants/reset.rs)
After each plant, `cargo xtask plants` puts its copy back to its state just before the plant, whatever the command did
(passed, failed, killed by the timeout). Source area: restored by content from a per-path stat record (added paths
removed, changed ones rewritten with a fresh mtime; text from the copy's stash or the tree, refused when the tree's file
changed since the run started, judged by a stat record of the tree, not a clock mark). Target area: hard links in
target/.plants-pre-plant, renamed back; a file rewritten in place is removed and reported lost (products rebuilt before
the next plant that reads them). One line per plant: `copy reset to its pre-plant state (recorded N paths, M hard
links, in Xs; reset in Ys: ...)`.

## Proof (all keke)
- BEFORE (origin/next code): plants-copy-reset-outputs-before2: shared copy, B1 CAUGHT although declared equivalent
  (its log holds A's PLANTED_A), B2 CAUGHT (D's leftover); alone B1/B2 EQUIVALENT. plants-copy-reset-outputs-before-killed:
  after D (killed by --timeout 90) B2 CAUGHT, log PLANTED_D.
- AFTER (branch code 432aa39ce; only a test-string clippy fix since): plants-copy-reset-outputs-after: shared B1 and
  B2 EQUIVALENT, alone EQUIVALENT, killed: B2 EQUIVALENT. Reset per plant: record 0.06 to 0.08 s, reset 0.07 to 0.09 s
  (about 11.9k paths).
- plants-copy-reset-outputs-t3: 50/50 plants:: unit tests. gate: red only on clippy (useless_format in the new test),
  fixed in 48c3a674b; gate2: green (775 tests). plants: 9/9 CAUGHT (handoff/PLANTS-COPY-RESET-OUTPUTS-plants.txt).
  precheck: GREEN on 141769622 (gate2, plants counted: prose-only since).
- Timing: plants-copy-reset-outputs-timing, the AFFECTED-PACKAGING-LD plants file (9 xtask plants) --copies 1, twice
  each, in exported trees on keke (head 48c3a674b, base 64eafd7ac; scratch ~/work/PLANTS-COPY-RESET-OUTPUTS/).
  Mean plant: 177.0 / 188.9 s with the reset, 184.8 / 196.7 s without (noise); runs 1953 / 1921 s vs 2036 / 2025 s.
  The reset itself: record 0.06-0.08 s + reset 0.07-0.11 s a plant (11.8k paths). Warm copy stayed warm.

## Not done / open
- Nothing open in scope. Team finding #29's workaround (`cargo xtask headers-gen &&` at the start of every header
  plant command) is no longer needed once this lands; KNOWLEDGE.md says so.

## Next step
None: handed back. If a later shift must redo a proof: keke scratch proof.sh <tag> [shared alone killed] in r1.
