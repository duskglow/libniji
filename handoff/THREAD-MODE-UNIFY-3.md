# THREAD-MODE-UNIFY-3: merge of next, and the fork registry in lock groups

Branch `task/thread-mode-unify-3` (from `task/thread-mode-unify-2` 96fd319e5). Merge commit b0745ed22; code head
fd319b6c5 (later commits touch handoff/ only). Scope: merge origin/next (coordinator note); then ruling #11293 (a), in
scope: the merge's red gate (FORK_MT_BOUND) fixed by extending the USED pillar to the registry.
The work itself is in handoff/THREAD-MODE-UNIFY-2.md and handoff/THREAD-MODE-UNIFY.md (not redone).

## What the merge carried (b0745ed22)

- xtask: next split affected.rs into affected/; the branch's XTASK_AUDITS row (`forkalloc.rs` -> `fork-locks`) is in
  xtask/src/affected/classify.rs. `static_list` is one entry per line, sorted; `fork-locks` sits after
  `fork-child-alloc`. affected.rs is next's.
- fork.rs: `child_reset(used: u32)` (next's `USED` bits) keeps the registry call first, under its mode gate
  (`Now::Shared`); `every_reset_is_gated` accepts exactly that line as a gate. The two `mod tests` are one.

## The red and its fix (8963262a7)

The first gate (`thread-mode-unify-3-gate`, on b0745ed22) was red on `hot_text_products::
init_data_clusters_hold_at_every_text_phase`: FORK_MT_BOUND (=7, exact, new on next with the fork cluster D-X.235)
measured 11 (10 at `data 0x2000`). Page map of the built libc.so.6 (nm against startup-state.list): the registry
read 46 lock statics on 14 pages, 9 outside the start/fork clusters (.data: cursors, nss SWITCH/HOST_CONF, UTMP_DB,
log GLOBAL, HT_CURSOR; .bss: a dozen small locks and dirtree POOL; .lbss: QUICK_HANDLERS, NETGROUP_CURSOR; first-call
tier: locale PERM_LOCK, intl LOCK).

Fix (ruling (a)):
- `niji_rt::sync`: `LOCK_GROUPS_USED` (in the fork cluster, startup-state.list), `group::*` (18 bits),
  `mark_group` (written once; bit 0 = no group, nothing written), `groups_used`, and `GroupMutex` (a `RawMutex`
  whose every take, `lock`/`lock_in`/`lock_raw`/`try_lock`/`*_mode`, sets its bit first; `held()` for a holder's
  condvar). Legacy `SpinLock::in_group`. `exit_handlers::Registry::in_group` (EXIT_HANDLERS stays group 0: start page).
- Every registry lock off the clusters is in a group; `free_gone_holders` frees the cluster locks always and each
  group only under its bit; `printf_registry::after_fork_child` checks its own bit. A `DIR` slot's lock is a
  `GroupMutex(DIRTREE)`, so a `DIR` opened while `Alone` and read by a thread later still marks the group (the walk
  that retires it runs). `fork-locks` counts `GroupMutex` as a lock type. D-22.38 says how the groups work.
- Tests: rt `a_group_mutex_marks_its_group_on_every_take` (every take path sets its bit; bits 28-31, no group's);
  fork test's holder also holds `terminal::TTY_LOCK` (a group lock), which both children find free. "Never used
  pays nothing" is FORK_MT_BOUND itself (the products fault test).

## Later commit: the groups run apart (fd319b6c5)

Gate-2 (8963262a7) passed the data-clusters test (FORK_MT_BOUND holds at 7) but went red on `hot_text_products::
init_zero_fault_calls_hold_at_every_text_phase`: `pre 0x800: strings 1 faults, want 0` (every other text pad 0;
gate-1 on the merge alone passed it). `free_gone_holders` had grown 992 -> 1104 bytes, and the fork tier is
packed before strings, so the groups went into the cold `free_used_groups(used)`, called only when a bit is set.
Gate-3 (fd319b6c5): the SAME single red. So the fork tier's size was not the cause. Unexplained: hot window bin 0 is
full both times (64492 of 64512 bytes) but has 103 members on gate-1 and 102 after; the build-wide text delta is
+11 KB over 650 symbols, mostly niji_legacy code this change does not touch (mb_compat mbrtowc/mbrtoc16, resolv,
accounting login_name: codegen units repartitioned after legacy changed). The per-tier comparison stalled because
the hot list's keys (v0 symbols) do not match `nm -C` names (scratch: hot-text.list, nm.txt = gate-1 build, nm3.txt).

## Jobs (mei, role s4)

- Final head 53fb44ecd (code fd319b6c5): `thread-mode-unify-3-gate-3` RED (1 of 11745, above);
  `thread-mode-unify-3-plants-3` GREEN: 8 of 8 CAUGHT (handoff/THREAD-MODE-UNIFY-3-plants.txt; group-read-unused caught by
  FORK_MT_BOUND, mode-gate-blind by every_reset_is_gated).
- Superseded: `thread-mode-unify-3-gate` (b0745ed22: FORK_MT_BOUND 11), `thread-mode-unify-3-gate-2` (8963262a7:
  the strings fault), `thread-mode-unify-3-plants` (b0745ed22, stopped), `thread-mode-unify-3-plants-2` (fd319b6c5:
  7 CAUGHT, group-read-unused SURVIVED: its mutant sat in the cold function the probe never runs; plant replaced).

## Exact next step

Find what moved the strings path at `pre 0x800`: build fd319b6c5 and b0745ed22 (`cargo xtask so`), diff the
traced hot lists (target/product/fast/hot-text.list: members per tier) and the symbol addresses of the strings
tier against 64 KiB windows; suspects in order: the inlined `mark_group` in `SpinLock::lock` and the
`GroupMutex` take paths (every call site grows by a load, test and branch), then legacy's codegen-unit
repartition. Fix that cause (an out-of-line mark, or the layout input that moved), not the bound. Then the direct
gate and plants again.

## Open / not done

- No plant for a DIR slot lock taken without its group (the fork test's holder also takes POOL, which marks it).
- Locks on the clusters' pages stay ungated by design; a lock moved off a cluster must join a group (nothing checks
  that but FORK_MT_BOUND).
