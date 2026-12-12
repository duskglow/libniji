# THREAD-MODE-UNIFY-4: the strings fault at `pre 0x800`, fixed at its cause (lock groups as const generics)

Branch `task/thread-mode-unify-4` (from `task/thread-mode-unify-3` dd94f2505). Code head 448faac33 (later commits
touch handoff/ only). No merge of next in this leg (none named). Earlier legs: handoff/THREAD-MODE-UNIFY-3.md,
-2.md and THREAD-MODE-UNIFY.md (not redone).

## The cause of the red (measured)

`hot_text_products::init_zero_fault_calls_hold_at_every_text_phase`: `pre 0x800: strings 1 faults, want 0`.
I reproduced it with the probe linked the way the test links it, plus `perf record -e page-faults:u -d`
(scratch probe.sh). The one fault is in `getrusage`, the probe's own counter (`minflt()`), not in a string call.
At `pre 0x800`, getrusage is the last traced member of bin 0 (the head bin, not window-aligned), at
0x41ff80..0x42003e. It straddles the 64 KiB boundary at 0x420000. Its tail after the syscall is the first
code to touch window 0x420000, so the fault lands inside f0..f1. At `pre 0x2000`, the same window holds printf's
`simple_conv`, so the count is 0.

Why the traced part grew: `EXIT_HANDLERS` is a `Registry` of group 0. The mark was a run-time field, so
`Registry::register` (atexit, at start-up) and `exit_handlers::run_all` (both in bin 0) gained a load of
`LOCK_GROUPS_USED`, a test, a branch and a cold call. In the head probe only those two bin-0 functions
reference `LOCK_GROUPS_USED`. Every `SpinLock` had also grown from 1 to 8 bytes (the `group: u32` field).

## The fix (73e5da2e6, 265eb360c, 13c0dab57, 448faac33)

- The group is a const generic of the lock type: `niji_rt::sync::GroupMutex<const G: u32>`, legacy
  `SpinLock<const G: u32 = 0>` (back to 1 byte), `exit_handlers::Registry<const G: u32 = 0>`. `mark_group`
  skips bit 0, so a lock of no group has no mark code at all. A grouped take tests a constant: a load of
  `LOCK_GROUPS_USED`, `test imm`, a branch not taken.
- The fork child's resets take the bit from the type: `GroupMutex::reset_if_used(used)`,
  `SpinLock::reset_if_used`, and `reset_lock_if_used(used)` on the structs holding a grouped lock (cursors,
  UtmpDb, nss Switch/HostConf/NetgroupCursor, log Global, Registry). `fork::free_used_groups` no longer pairs a
  hand-written bit with each lock. dirtree's walk is still gated on `group::DIRTREE` (a function, not a lock).
- `fork-locks` (xtask/src/forkalloc.rs): a struct field strips any generic argument (`GroupMutex<G>`); a static
  strips only `<{ ... }>` and skips `&'static` in signatures (a wider strip took `&'static GroupMutex<..>` in
  dirtree's `dir_lock` and `thread::Debug<'static>` for locks). The count is 57 files, as on the pre-change base.
- D-22.38 says the group is the type's const generic and the child resets through `reset_if_used`.

## Verified so far

- Fast products on the fix (role s3): `init_zero_fault_calls_hold_at_every_text_phase` and
  `init_data_clusters_hold_at_every_text_phase` pass (pre 0x800 strings 0; FORK_MT_BOUND holds). Probe: minflt 0.
  The fork tests, the rt group test and the fork-locks unit tests pass. Clippy, static and precheck are green.
- Jobs (mei, role s3): `thread-mode-unify-4-gate-3` on 448faac33: GREEN, 27 suites, 11745 passed, 0 failed, conformance
  137 passed, 4 WARN lines (edge, not failures). The selection names FULL steps for the chain's files
  (startup-state.list, xtask main.rs, mode_reads.tsv): FULL is the train's. `thread-mode-unify-4-startup-rel`:
  NIJI_FULL_PROFILE=1 `cargo xtask nextest --test hot_text_products` on release products of 448faac33 (RAM copy):
  45 passed. `thread-mode-unify-4-plants-4` on d2cea2693: 4 CAUGHT, 1 EQUIVALENT (mark-group-0), 0 SURVIVED (results in
  handoff/THREAD-MODE-UNIFY-4-plants.txt).
- Superseded: `thread-mode-unify-4-check` (pre-commit verification, green), `-gate`, `-plants`, `-gate-2`,
  `-plants-2` (killed while queued: a fork-locks fix and the record followed), `-plants-3` (4 CAUGHT, mark-group-0
  SURVIVED: equivalent, now marked so), `-so-head`, `-so-base` (builds for the diagnosis).

## Lock-heavy rows (brief's question)

Rows that take a grouped lock per call: `readdir_entry`, `opendir_readdir_closedir_1000`,
`fdopendir_readdir_closedir_99` (DIR slot lock, `DIRTREE`), `gettext_found` (intl lock). Counted on release
products (NIJI_FULL_PROFILE=1) for b0745ed22 (no mark) and the final head: jobs `thread-mode-unify-4-counts-base`
and `thread-mode-unify-4-counts` (both rc 2, but only because my script grepped a services counter file the bench
did not write; the counted rows are in the logs). niji instructions per call, base -> head:
`readdir_entry` 1589.4 -> 1583.5; `opendir_readdir_closedir_1000` 1600193.1 -> 1594633.1;
`fdopendir_readdir_closedir_99` 166319.7 -> 168346.5 in the first counts job (+1.2%). Recount (`thread-mode-unify-4-recount-base`, `-recount`, 5 counted runs each):
fdopendir_99 166499.9 -> 166361.9, opendir_1000 1592265.2 -> 1596396.9, readdir_entry 1581.3 -> 1585.6. The same
head build read 168346.5 and then 166361.9 on fdopendir_99, and the same base build read 1589.4 and then 1581.3 on
readdir_entry: the differences are within each build's own run-to-run variation, so no row is measurably slower. The
bench is single-threaded, so the DIR lock is never taken (`lock_unless_alone`) and the mark never runs on these
rows. `cbench_services` wrote no
counted rows, so there is no gettext number. Decision: the per-take mark stays (a grouped take tests a constant);
no measured row shows a mark cost.

## Exact next step

None (COMPLETE). If a later count shows a grouped row slower in a threaded program,
move the mark from every take to a group's first use. For a DIR, mark at slot creation (`new_dir_slot`): a DIR
lock can be held only after opendir. For a static lock, mark in its subsystem's entry. Keep the type-level group
for the reset.

## Open / not done

- No plant for a SpinLock group reset (the fork test's holder holds no SpinLock); `group-reset-skipped` covers
  the GroupMutex form of the same test.
- Locks on the clusters' pages stay ungated by design. A lock moved off a cluster must join a group; only
  FORK_MT_BOUND checks that.
