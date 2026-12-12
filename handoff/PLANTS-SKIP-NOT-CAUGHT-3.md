# PLANTS-SKIP-NOT-CAUGHT-3: one SKIPPED-line parser; comments current (review R1 blocking items)

Branch `task/plants-skip-not-caught-3`. Code head 4c5705b79 (later commits: plants file, handoff). It holds
PLANTS-SKIP-NOT-CAUGHT and -2's work (read `handoff/PLANTS-SKIP-NOT-CAUGHT-2.md`) plus this leg's fixes for
review CR-PLANTS-SKIP-NOT-CAUGHT-2-R1. Role shiki sh5, synced with `--base origin/next` (the whole chain, not
only this leg). Jobs: `plants-skip-not-caught-3-gate` (direct tier), `plants-skip-not-caught-3-plants`
(`handoff/PLANTS-SKIP-NOT-CAUGHT-3-plants.txt`, 6 plants, dir `/mnt/zram/claude/PLANTS-SKIP-NOT-CAUGHT-3/plants-1`).

## What this leg changed
- **Blocking 1: one parser.** `xtask/src/skip_line.rs` parses `SKIPPED <set>: <reason> (xN)` and returns set,
  reason and fold count. `affected`'s `count_skips` and the plants judge (`plants/skips.rs`) both use it.
  Whitespace in a set is decided once, there: a set is one word with no white space, which is how the producers
  write it (skip_note: a test binary or a `_products` module; transcript: a path). So `SKIPPED (as wanted): ...` and
  `SKIPPED (static target only): ...` (set-less xtask test lines, hidden by libtest on a pass) are no longer counted
  by `affected`. The plants file's `skips:` field accepts exactly the sets the parser can yield
  (`skip_line::is_set`), so a transcript path such as `transcripts/x.txt` can now be declared. This was a non-blocking
  review note; it falls out of the same rule.
- **Blocking 2: comments.** The judge doc now gives all three `by` cases (None for a pass or a build timeout,
  `timeout: ...` for the limit, else the catcher's text). The story-id tags are gone from code comments and docs
  (plants.rs, copies.rs, parse.rs, skips.rs, oracle.rs, docs/plants.md). The judge and the docs point at D-X.250.
  The survey count is gone from copies.rs. The long lines are wrapped. The WARN-SKIP field docs no longer say
  "only because they skipped", which the tool cannot know.
- Tests: the two existing skip-line tests (affected `skipped_lines_are_counted_with_their_repeats`, plants
  `skip_lines_are_read_from_a_log`) gain a set that is not one word. The plants test also gains a transcript path,
  and `the_expected_skips_field_is_parsed` gains `skips:transcripts/x.txt`.

## Not done (review notes outside this leg's scope)
- The `oracle::locale` partial-dest removal has no test or plant.
- Skips are seen only when the log shows them: raw `cargo nextest run` without NIJI_SKIP_LOG hides them, and
  `SKIPPED: ...` lines with no set (xtask/src/so/tests.rs, tz_tools.rs, several products tests) are seen by neither
  reader. The systemic fix: route those through skip_note (or an xtask equivalent) so every skip names a set.
- `msg_ran` is still computed in the caller (plants.rs). Moving it into `judge` would read better.
- The cost of carrying `target/test-locales*` into each cold copy is not measured. The `*.tmp-*` exclude misses
  `<name>.tmp.<pid>.<tid>` temporaries, which are harmless leftovers.

## Results
On 9c4f7c01a (same code as the final head): gate `affected: ok`, rc 0 (77 test targets,
`SKIPPED lines: 0`). Plants 6/6 CAUGHT (results block in the plants file).

## Next step
None: ready to land.
