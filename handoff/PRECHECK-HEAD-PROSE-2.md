# PRECHECK-HEAD-PROSE-2 handoff

Branch `task/precheck-head-prose-2` (continues `task/precheck-head-prose`). The code head is 21ba5f6bb, unchanged in
this run. This run added prose only: this note, the plants file and the report.

## State
- xtask half (one prose rule `PROSE_DIRS`, git-side prose-only head NOTE): as in `handoff/PRECHECK-HEAD-PROSE.md`.
- liella-ops half (handback.py, tested_diff on a role-holds-A head RED): applied by the coordinator as cb0f27f
  (infra change #7). Not part of this branch.
- Lead number: 40 of 40 replayed head-RED (A,B) pairs since 12-01 are prose-only (`handoff/PRECHECK-HEAD-PROSE-replay.tsv`).

## Proof on this head (shiki, role sh4)
- clippy and `cargo xtask static` were clean on the inherited head before any change.
- Gate `precheck-head-prose-2-gate`: `cargo xtask affected --run` ran the xtask bounded set (xtask unit tests,
  clippy, static, cheap FULL steps), rc 0. `affected` prints `FULL: the train's`, and that remains the train's job.
- Plants `precheck-head-prose-2-plants` (`handoff/PRECHECK-HEAD-PROSE-2-plants.txt`): 4 of 4 CAUGHT (exact-match
  head, code let through as prose, pathspec drift, is_prose drift).
- The earlier gate `precheck-head-prose-gate` had rc 0, but it tested an older sync (a fuzz/ difference). It is superseded.

## Next
Nothing in scope remains. Land through the train.
