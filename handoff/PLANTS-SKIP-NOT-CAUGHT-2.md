# PLANTS-SKIP-NOT-CAUGHT-2: a skip is not a catch (continuation)

Branch `task/plants-skip-not-caught-2`. Code head c54b1f185 (later commits: handoff only). It holds
PLANTS-SKIP-NOT-CAUGHT's work (32b260ca3, read `handoff/PLANTS-SKIP-NOT-CAUGHT.md` for it) plus one change.
Jobs on mei role s1: `plants-skip-not-caught-2-gate` (direct tier) and `plants-skip-not-caught-2-plants`
(`handoff/PLANTS-SKIP-NOT-CAUGHT-2-plants.txt`, 9 plants, dir `/mnt/zram/claude/PLANTS-SKIP-NOT-CAUGHT-2/plants-1`).
The previous leg's shiki jobs (rc 0, 7/7 CAUGHT) tested 32b260ca3 and do not cover this head.

## What this leg changed
- **A `msg:` match outside the skip lines stands as a catch** (`skips::judge` gets `msg_ran`, `skips::without_skips`,
  `exec::text_matches`). The reason: the catcher reads cargo test and nextest logs only. A
  `cargo xtask transcript check` plant (90 in the plants files, all with `msg:MISMATCH...`) failed with nothing named.
  Whenever another transcript in the run printed `SKIPPED <name>: needs user and mount namespaces` or `no cc`, its real
  `MISMATCH` catch turned SURVIVED. The original brief's bar says no existing plant may get a worse verdict, and this
  was the one class that could, so the fix is in scope. A `msg:` that matches only a skip line (a loose regex such as
  `msg:localedef`) still does not count as a catch. Tested by two new cases (s5, s6) in
  `a_plant_whose_catcher_skipped_is_not_caught`.
- Decision row D-X.250 (`records/decisions/D-X/D-X.250.toml`, reserved via ops). The tracked views are
  train-owned, so `records-gen` was not run in place.

## Bar: existing plants files (survey, not replay)
Scratch survey of 1193 plants files plus docs/plants.md (about 7,700 plant lines):
- A verdict can get worse only when the plant failed, nothing in the log is named and its `msg:` does not match
  outside the skip lines. A plain pass is SURVIVED either way, and now also names the skipped sets.
- Only two things print `SKIPPED <set>:` lines: test binaries (`skip_note`), whose logs the catcher names, and
  `cargo xtask transcript`, which the `msg_ran` rule now covers.
- No `msg:` regex in any plants file matches a skip line. No transcript plant is rc-only.
- Expected newly SURVIVED rows: none, apart from a true skip-only catch, which is the target of this story.

## Open (not done)
- The `oracle::locale` partial-dir fix (previous leg) has no plant: a plant would need a host localedef test of a
  partial cache entry.
- Seven tests run `localedef` themselves and may have the same partial-entry rename flaw. The systemic fix is to
  route them through `oracle::locale` (listed in the previous handoff).

## Results on c54b1f185
Gate `affected: ok`, rc 0. Plants 9/9 CAUGHT (`handoff/PLANTS-SKIP-NOT-CAUGHT-2-plants.txt` holds results.txt).

## Next step
None: ready to land.
