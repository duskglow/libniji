# PLANTS-SKIP-NOT-CAUGHT-4: merge next (build-time module registry); no behaviour change

Branch `task/plants-skip-not-caught-4`, continuing `task/plants-skip-not-caught-3` (read
`handoff/PLANTS-SKIP-NOT-CAUGHT-3.md` and `-2.md` for the design: a skip is not a catch, one SKIPPED-line parser).
Role shiki sh5, synced with `--base origin/next` (the whole chain, not only this leg).

## What this leg did
- Step 0 on the inherited head 384618a5b: `cargo xtask clippy` rc 0, `cargo xtask static` rc 0.
- Merged origin/next (207202317) in c97e2f797. Two conflicts, resolved on merit:
  - `xtask/src/main.rs`: took next's side. `xtask/build.rs` now registers every module from its own file, so
    `skip_line.rs` needs no `mod` line (it compiles and its tests run under the registry).
  - `xtask/src/plants.rs`: kept both submodule lines (this branch's `skips` and next's `mutants`).
- Checked next's other changes against this branch's assumptions: the products tests moved to `crates/products`,
  but the localedef output is still `target/test-locales*` (what `plants/copies.rs` carries). The SKIPPED-line
  producers (skip_note) have the same shape.
- Plants file `handoff/PLANTS-SKIP-NOT-CAUGHT-4-plants.txt`: leg 3's six parser plants, plus two leg-2 judge plants
  on `skips.rs` and `plants.rs` (the conflicted file). Each pattern matches the merged code once.

## Results (on the final code head; later commits only add handoff files)
- Gate `plants-skip-not-caught-4-gate`: `affected: ok`, rc 0, 77 of 327 test targets (includes the xtask unit
  tests), `SKIPPED lines: 0`.
- Plants `plants-skip-not-caught-4-plants` (dir `/mnt/zram/claude/PLANTS-SKIP-NOT-CAUGHT-4/plants-1`):
  rc 0, 8 of 8 CAUGHT (results block in the plants file; the catchers are named under `modules::`, the registry).
- Counts: none. This is an xtask-only change with no measured row.

## Decisions in force
D-X.250 (the judge). No new decisions.

## Open (not this leg's scope: the coordinator scoped it to the merge)
- The code-health ratchet (D-X.233; notes now, red once `ratchet::ENFORCED` flips) names this branch's code:
  `branchy_fns plants/parse.rs::parse_line` (29 decisions, bound 25), `grown_fns plants.rs::run_copy`
  (256 -> 273 lines), and long lines in plants.rs, plants/copies.rs, exec.rs, parse.rs, skips.rs and skip_line.rs.
  Fixing them means wrapping the lines, moving the skip handling out of `run_copy` into `skips` (that also moves
  `msg_ran` into the judge, a review note from leg 3) and splitting `parse_line`. Do this before the ratchet turns red.
- Carried from leg 3: no test or plant covers `oracle::locale`'s removal of a partial destination. Set-less
  `SKIPPED:` lines are seen by neither reader (the systemic fix: every skip goes through skip_note, so it names a set).
  The cost of carrying `target/test-locales*` into a cold copy has not been measured.

## Next step
None for this leg: ready to land. Before the ratchet turns red, the health items above
belong in a follow-up story.
