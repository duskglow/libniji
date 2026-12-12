# THREAD-MODE-UNIFY-6: the xtask registry conflict with next, resolved

Branch `task/thread-mode-unify-6` (from `task/thread-mode-unify-5` 28159e2e0). Code head 1438f678d, the merge of
origin/next 207202317 (later commits touch handoff/ only). Earlier legs: handoff/THREAD-MODE-UNIFY-5.md, -4.md,
-3.md, -2.md and THREAD-MODE-UNIFY.md (not redone). This leg changes no library code (the coordinator's scope).

## What was done

- Step 0 on the inherited head 28159e2e0 (keke, role r1): `cargo xtask clippy` rc 0, `cargo xtask static` rc 0.
- `git merge origin/next` gave two conflicts, `xtask/src/main.rs` and `xtask/src/forkalloc.rs`. XTASK-CHECK-REGISTRY-4
  makes each module register its static checks in its own `STATIC_CHECKS` list, which xtask/build.rs collects.
  - `main.rs`: next's file, unchanged (the branch's diff against next has no main.rs line). That drops the chain's
    hand-list entry for `fork-locks` and its `cargo xtask fork-locks` subcommand arm. `fork-child-alloc` has no arm
    either. The check still runs in `cargo xtask static` and in precheck by name (both read `static_list()`).
    Correction (leg 7): `affected` does call it (classify.rs XTASK_AUDITS, the forkalloc.rs row), and without the arm
    the command printed usage and exited 0, so this gate's `ok cargo xtask fork-locks` ran no scan. Leg 7 restores the arm.
  - `forkalloc.rs`: the chain's `fork-locks` code stays as it was. The module's `STATIC_CHECKS` lists
    `fork-child-alloc` and `fork-locks`.
- The merge brings in the auto-merged `mode_reads.rs`, whose `STATIC_CHECKS` (`alloc-grant`, `mode-reads`) is next's.
- On the merge: `cargo xtask static` rc 0, and the check runs as `fork-child-alloc: ok (43 files)` and
  `fork-locks: ok (57 files)`. `cargo xtask clippy` rc 0. `cargo xtask precheck`: GREEN (38 checks).

## Jobs (keke, role r1)

- `thread-mode-unify-6-gate` on 1438f678d: GREEN (rc 0), 27 suites (1 skipped), 11785 passed, 0 failed,
  conformance 142 passed, not escalated to FULL. It printed 5 WARN lines (leg 5 had 4), none a failure. Four are
  hot_text_products page-fault counts over their count bound while the page-fault ratio to the reference passes
  (coreutils-shaped 1158 of 1154, first localtime_r 1162 of 1125, localtime_r with mktime 1162 of 1125,
  start-up-only 358 of 345, the last also in leg 5). The fifth is window bin 0 at 64300 of 64512 bytes. This leg
  adds no library code, so they come from the code merged with next; where they come from is not measured.

## Open / not done

- Static prints a D-X.233 note (not a red): `tier_fns_untagged` for `Heap::alloc_small_failed` in crates/rt/src/heap.rs.
  That file is unchanged against next, so the note is next's.
- Carried from earlier legs: the code-health notes listed in handoff/THREAD-MODE-UNIFY-5.md, and no plant for a
  SpinLock group reset.

## Exact next step

None if the gate is green: the branch goes to the train.
