# EBC-MODE-TYPES-4: thread-mode claims are their own class in mode-reads, no baseline

Branch `task/ebc-mode-types-4` (EBC-MODE-TYPES-3's branch, head 56d9bb644, plus this run; stacked, not rebased on
next). Decision D-22.38 (record updated). Read `handoff/EBC-MODE-TYPES.md`, `-2.md`, `-3.md` first.

## What this run did (review CR-EBC-MODE-TYPES-3-R2, blocking 1; nothing else)

- `xtask/src/mode_reads.rs` now has two classes. **Plain reads** (`reads()`: `alone()`, `lock_alone()`,
  `LOCK_ALONE`, `SINGLE_THREADED.load`, `__libc_single_threaded.load`) keep the per-file ratchet in
  `mode_reads.tsv` (unchanged: stdio 11, thread 4, dirtree 1, fork 1). **Claims** (`claims()`:
  `Alone::assume(` and a `bool` named for the mode) have no baseline: any claim is red in every library file except
  `crates/rt/src/thread/mode.rs`. The hole the review found (remove an `alone()` read in a baselined file, add
  `alone: bool` or `Alone::assume()`, the total is unchanged and the check stays green) is closed.
- The check body is `check(files, base, seen)`, pure, so unit test `a_baselined_file_cannot_trade_a_read_for_a_claim`
  runs it on a file baselined with 2 reads and makes both trades (bool and `Alone::assume()`); it also shows
  mode.rs may do both. `finds_each_form` and `finds_the_mode_carried_as_a_bool` now check which class each form is in.
- Texts: the module doc of `mode_reads.rs` describes both classes; the `mode.rs` module doc and D-22.38 say the
  claims are rejected in every library file but mode.rs, with no baseline. Commit e1e62e4d3 says what was done.
- Plants (`handoff/EBC-MODE-TYPES-4-plants.txt`): `bool-trade-dirtree` (dirtree's `lock_unless_alone` drops its
  `alone()` read for a helper taking `alone: bool`, fed `true`), `assume-trade-thread` (`thread::serialized` drops
  its `alone()` read for `Alone::assume()`). Both run `cargo check -p niji-boundary` first, so the mutants
  compile, and their message regex matches only the claims line, not the ratchet's "lower its row".
  `claims-baselined` puts the claims back under the baseline in the check and must be caught by the new unit test.

## Not done on purpose (the coordinator: "Nothing else")

- Review R2 note 1 (share `wait_blocked_in_syscall` with `parked_waiter`, longer waiter timeout) and note 2 (the
  name rule misses `alone:bool` / `alone : bool`, flags `standalone: bool`, its message does not hint at renaming).
- Earlier non-blocking notes listed in `handoff/EBC-MODE-TYPES-3.md` (an alias `use ..::Alone as A; A::assume()`
  is still missed by token text).

## Migration list (unchanged)

1. Unify boundary `alone()` (`__libc_single_threaded`) with the sticky byte, with the stdio migration (ruling #10558).
2. The rest of boundary `alone()`: `thread::serialized`, `thread::each_block`, dirtree's `lock_unless_alone`,
   `fork`'s lock sweep, then `alone()` itself. Each migration lowers its file's row; a claim is red there now.
3. `TryVec`/`TryBox` taking `Alloc<'_>`: its own story.

## Jobs (shiki, role sh3), on code head e1e62e4d3

- `ebc-mode-types-4-gate` (direct tier): green (rc 0). Two WARN lines (under 1% headroom, not failures):
  `hot_text_products` page-fault bounds `init_fork_child_stays_within_its_page_fault_bound` 715 of 715 and
  `init_short_programs_stay_within_their_page_fault_bounds` 345 of 345; this change touches no library code.
- `ebc-mode-types-4-plants`: 3 of 3 CAUGHT (results in the plants file). Both trade mutants rebuilt the products
  (about 400 s each) although their command only checks and runs xtask.
- Later commits change only handoff/ files.
- No counts job: the change is in xtask and doc text only; no library code path changed.

## Exact next step

Land (review round 3 if the coordinator wants one). Then the coordinator briefs item 1 of the migration list.
