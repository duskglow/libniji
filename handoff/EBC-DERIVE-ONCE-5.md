# EBC-DERIVE-ONCE-5: merge of next (continues EBC-DERIVE-ONCE-4)

Branch `task/ebc-derive-once-5` (stacks on `task/ebc-derive-once-4`; head: see the report). This leg only merges
origin/next, as the coordinator ordered. The change itself was reviewed and approved: read
`handoff/EBC-DERIVE-ONCE-4.md` and the earlier legs' pages for what it does.

## The merge (26c138f8f, a merge commit; no rebase, no force)
- The only conflict was `xtask/src/main.rs`. next added `safe-statics`, `measure-sites` and the `waste` module on the
  lines where this branch adds `memo-sites`. Both sides are kept:
  - the `mod memos; mod rustlex;` lines next to `mod waste;`;
  - both `memo-sites` dispatch arms next to `measure-sites` and `waste-counts`;
  - `("memo-sites", memos::check)` after `float-casts` in `static_list` (49 -> 50 entries).
- Everything else merged cleanly. Checked for semantic overlap: next's only change under `xtask/src/plants/` is the
  new `clock.rs` (nothing uses the lexer that moved to `rustlex`); precheck's `fix("memo-sites")` entry merged
  cleanly; `cargo xtask memo-sites` exits 0 on the merged tree (next added no unlisted memo site).

## State at hand-back (mei role s2)
- precheck on the merge head: GREEN (37 checks; clippy, msrv and static included).
- ebc-derive-once-5-gate: `cargo xtask affected --run --base origin/next` on the merge head. Direct tier over the
  chain's 34 changed files: 28 suites ok (1 skipped), 9785 tests passed, 0 failed; conformance 60 passed; rc 0.
- ebc-derive-once-5-plants: `handoff/EBC-DERIVE-ONCE-5-plants.txt`. These are EBC-DERIVE-ONCE-4's 6 memos plants
  rerun on the merged head (6 CAUGHT), plus `merge-drops-memo-sites`: a merge that loses the `static_list` entry must fail to
  build, because the array length is checked at compile time (CAUGHT: 7/7).
- Commits after the merge are handoff-only. The role was BUSY with the queued gate, so plants read a copy of the
  plants file from the story's work directory. The final head was synced after both jobs ended.

## Open / next
- Unchanged from EBC-DERIVE-ONCE-4: its review notes (walk's silent `read_dir` errors, the long one-line test source,
  the unread-file test); the next adopters (`Conventions::of`, `rpmatch`, `Time::eras()`, `alt_digit`); and the
  line-based xtask scanners that could move to `rustlex`.
- The static_list conflict recurs with every story that adds a check. Its fix is the self-registering check list
  owed after XTASK-SPLIT, not anything on this branch.

## Do not redo
- The merge resolution above. The part rule of EBC-DERIVE-ONCE-4.
