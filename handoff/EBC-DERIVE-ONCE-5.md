# EBC-DERIVE-ONCE-5: merge of next (continues EBC-DERIVE-ONCE-4)

Branch `task/ebc-derive-once-5` (stacks on `task/ebc-derive-once-4`; head: see the report). This leg only merges
origin/next, as the coordinator ordered. The change itself was reviewed and approved: read
`handoff/EBC-DERIVE-ONCE-4.md` and the earlier legs' pages for what it does.

## The merges (merge commits; no rebase, no force)
- 26c138f8f merged next at ad645802e. next then moved while its gate ran (the mode-reads check and the chain review
  REVIEW-EBC-DERIVE-ONCE landed), so be9fa6ef4 merged next again at c2f4fa143. Both conflicts had the same shape,
  in `xtask/src/main.rs` only, and were resolved the same way (static_list 49 -> 50, then 51 -> 52):
- First merge: next added `safe-statics`, `measure-sites` and the `waste` module on the
  lines where this branch adds `memo-sites`. Both sides are kept:
  - the `mod memos; mod rustlex;` lines next to `mod waste;`;
  - both `memo-sites` dispatch arms next to `measure-sites` and `waste-counts`;
  - `("memo-sites", memos::check)` after `float-casts` in `static_list` (49 -> 50 entries).
- Everything else merged cleanly. Checked for semantic overlap: next's only change under `xtask/src/plants/` is the
  new `clock.rs` (nothing uses the lexer that moved to `rustlex`); precheck's `fix("memo-sites")` entry merged
  cleanly; `cargo xtask memo-sites` exits 0 on the merged tree (next added no unlisted memo site).
- Second merge: next added `mod mode_reads`, the `mode-reads` and `alloc-grant` arms, and `mode-reads` in static_list.
  The rest merged cleanly, including next's edit to `crates/core/src/locale/mod.rs`, which this chain also changes.

## State at hand-back (mei role s2)
- On the final merge head be9fa6ef4: precheck GREEN (37 checks; clippy, msrv, static and mode-reads included);
  `cargo xtask memo-sites` exits 0.
- ebc-derive-once-5-gate2: `cargo xtask affected --run --base origin/next`. Direct tier over the chain's 34 changed
  files: 28 suites ok (1 skipped), 9807 tests passed, 0 failed; conformance 60 passed; rc 0.
- ebc-derive-once-5-plants2: `handoff/EBC-DERIVE-ONCE-5-plants.txt`. These are EBC-DERIVE-ONCE-4's 6 memos plants
  rerun on the merged head, plus `merge-drops-memo-sites`: a merge that loses the `static_list` entry must fail to
  build, because the array length is checked at compile time. 7/7 CAUGHT, rc 0.
- Superseded: ebc-derive-once-5-gate and ebc-derive-once-5-plants. Both were green (9785 tests passed; 7/7 caught)
  but ran on the first merge head 26c138f8f.
- Commits after be9fa6ef4 are handoff-only. At hand-back, next (b4b6f968f) merges with this branch without conflict.

## Open / next
- REVIEW-EBC-DERIVE-ONCE (plan/reviews/, landed on next during this run) recommends a counts job on the merged head
  (cbench_time, cbench_locale) against next on the same host, plus a freeze of memo-sites. Not run here: the
  coordinator ordered merge-only. Routed as RULING NEEDED in the hand-back.
- Unchanged from EBC-DERIVE-ONCE-4: its review notes (walk's silent `read_dir` errors, the long one-line test source,
  the unread-file test); the next adopters (`Conventions::of`, `rpmatch`, `Time::eras()`, `alt_digit`); and the
  line-based xtask scanners that could move to `rustlex`.
- The static_list conflict recurs with every story that adds a check. Its fix is the self-registering check list
  owed after XTASK-SPLIT, not anything on this branch.

## Do not redo
- The merge resolution above. The part rule of EBC-DERIVE-ONCE-4.
