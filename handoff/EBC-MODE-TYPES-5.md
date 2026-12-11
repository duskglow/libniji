# EBC-MODE-TYPES-5: merge of next, and the token texts say what holds

Branch `task/ebc-mode-types-5` (EBC-MODE-TYPES-4's head 4731beab3, then the commits below). Decision D-22.38
(record updated). Read `handoff/EBC-MODE-TYPES.md` and `-2.md` through `-4.md` first. Review:
`handoff/CR-CHAIN-EBC-MODE-TYPES.md` on `task/cr-chain-ebc-mode-types`.

## What this run did

1. **Merge of origin/next** (9d692b6a9, a merge commit). Only `xtask/src/main.rs` conflicted, with two
   add/add hunks, and both sides are kept. The mod list gets `mod mode_reads;` and `mod waste;`. `static_list`
   grows to 51 entries: next's `safe-statics` and `measure-sites` plus this branch's `mode-reads` and `alloc-grant`,
   all after `float-casts`, where each side put its own. The other files changed on both sides (boundary heap.rs and
   stdio.rs, startup-state.list, xtask affected.rs) merged without conflicts that git or I could find. Proof:
   `cargo xtask static` on the merged head prints all four checks' lines and exits 0.
2. **Chain review blocking item 1** (61d20f889, text): crates/rt/src/cap.rs, the comment on boundary heap.rs's `A`
   and D-22.38 no longer claim that code without a token cannot allocate. They now say what the compiler checks:
   code holding neither an `Alloc` nor a legacy `Ctx` cannot call the heap's block entries. Nothing more is
   promised. The global allocator (`TryVec`/`TryBox`) needs no token, and neither do boundary's public `heap::CTX`
   (public token field) and `rust_alloc`. The fork child is kept from allocating by `fork-child-alloc`, not by the type.
   **My wording is narrower than the review's suggestion.** The review proposed "the compiler guarantee covers rt,
   core and legacy code not handed an Alloc or a Ctx". That is false too: legacy non-test code allocates through
   `TryVec` (e.g. `legacy/src/intl.rs:207`), and core and legacy both `extern crate alloc`.
3. **Review notes** (same commit): `Alloc::lend` dropped (no callers). `map_large` uses the repo's usual
   `#[allow(clippy::too_many_arguments)]` with a reason (43 uses) instead of a tuple parameter, as `resize_held`
   does, and passes the same values. Plan and story ids (MUTEX-2, EBC-MODE-TYPES) in the new comments
   (boundary thread.rs, startup-state.list, the mode.rs test, D-22.38's body) now point at D-22.38. The `story =` field of
   the record stays (schema). D-22.38 now states the assumption that every task that shares memory is created
   through the library (thread creation and `clone(3)` call `leave()`, the spawn with `CLONE_VM` and `CLONE_VFORK`
   suspends its caller); a raw `syscall(SYS_clone/SYS_clone3, CLONE_VM)` skips `leave()`.
4. 64209537c: D-22.38 named the flags `CLONE_VM|CLONE_VFORK`, a bare `|` that the records check rejects in a table
   cell. Reworded.

## Not done on purpose

- The `MUTEX-2` comments in `crates/rt/src/pthread_sync.rs` (lines 229, 308) and `rt/tests/pthread_sync.rs:123`
  were on next before this chain, so I left them.
- Plants: none. The coordinator ruled none are needed for text. The merge changed only the static-check wiring,
  and the static output shows it. `map_large` behaves the same (the gate's heap tests run it).

## Follow-up rows (from the review; not this chain)

- Make the allocation token non-ambient in boundary (`CTX` not a pub static with a pub token). Needed before cap.rs
  can claim more.
- HEAP-LARGE-MODE regression guard: no Rust test runs the `Alone` instantiation of the large path, so a mutant that
  always picks `Shared` survives. Also a libc.so `.text` size row for the duplicated large path.
- Probe whether `syscall()` should leave the thread mode for `clone`/`clone3` with `CLONE_VM`.
- Migration list from `handoff/EBC-MODE-TYPES-4.md` (unify boundary `alone()` with the sticky byte; the rest of
  boundary `alone()`; `TryVec`/`TryBox` taking `Alloc<'_>`).

## Jobs (mei, role s2)

- `ebc-mode-types-5-gate` (direct tier) on code head 64209537c: green (rc 0, 51 min, queued 10 min). Four WARN lines at
  their bounds, not failures: `init_fork_child_stays_within_its_page_fault_bound` 715 of 715 and
  `init_short_programs_stay_within_their_page_fault_bounds` 345 of 345 (as in -4), and
  `init_dynamic_start_system_calls_stay_within_their_bounds` openat 5 of 5 (dynamic empty, dynamic clock).
- precheck: run by hand on 61d20f889, red only for the records `|` fixed in 64209537c; static green on 64209537c.

## Exact next step

Land. Then the coordinator briefs the follow-up rows above.
