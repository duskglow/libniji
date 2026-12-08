# HOT-TEXT-BOUNDS-TABLE-2: next merged into the bounds table

Branch `task/hot-text-bounds-table-2` (starts at task/hot-text-bounds-table e242490d2); merge commit 50beb1b0f
(origin/next eb631ebb9), plants file on top, this note on top of that.

## What changed
- Merged origin/next. The only conflict was `crates/core/tests/hot_text_products.rs`: next's d1134c357
  (PTHREAD-STACK-RLIMIT-ONCE, D-22.31, coordinator ruling #9205) raised three of the old constants. Resolved
  by keeping the constants gone and carrying the values into `crates/core/tests/data/hot_text_bounds.tsv`,
  with a history line at the end of each row's block:

  | row | before (table) | after (next's value) |
  |---|---|---|
  | EMPTY_CALLS | 24 | 25 |
  | THREE_CALLS | 51 | 52 |
  | CLOCK_CALLS | 24 | 25 |

- No other bound in hot_text_products.rs changed on next between the branch base 16befcb7e and eb631ebb9:
  `git diff 16befcb7e eb631ebb9 -- crates/core/tests/hot_text_products.rs` is the one hunk of the three constants
  (d1134c357); crates/core/tests/data/ is untouched on next.
- The parent story's plants file still plants `EMPTY_CALLS 24`; after this merge that pattern no longer matches.
  `handoff/HOT-TEXT-BOUNDS-TABLE-2-plants.txt` replaces it for these rows: each plant puts one row back to its
  value before the ruling, and the syscall-bound test must fail through the table.

## Proof
See the report (handoff/reports/HOT-TEXT-BOUNDS-TABLE-2.json) for the job labels and results (mei, role s2).
- Gate `hot-text-bounds-table-2-gate` (mei, merge head 50beb1b0f + plants file): rc 0, direct tier, 39 tests of
  niji::hot_text_products passed, cargo xtask static ok. COUNT lines: dynamic empty 25 calls (bound 25), three 52
  (bound 52), clock 25 (bound 25): each count sits at its new bound.
- Plants `hot-text-bounds-table-2-plants` (mei): 3 of 3 CAUGHT (each row back at its pre-ruling value fails
  init_dynamic_start_system_calls_stay_within_their_bounds with that row's message).
- The same verdicts as next: next's CI gate (ci-gate-eb631ebb9, mei) passed the 37 hot_text_products tests it has;
  this branch's gate passed the same 37 plus its two table-harness tests (per-test PASS lists compared, no difference).

## Next
None for this story.
