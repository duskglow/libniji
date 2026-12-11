# FORK-CHILD-FOLLOWUPS: the fork child keeps its signal dispositions and thread caches; stacks reset tested

**Branch** `task/fork-child-followups` from origin/next 7ae60b5bd. Build role mei:~/w/s1 (Skylake-SP). Items cut from
STATIC-DATA-BIN-ROOM-5 (handoff/STATIC-DATA-BIN-ROOM-5.md).

## Done

* **(a) Signal dispositions** (#11087). `spawn::after_fork_child` no longer restores the SIGINT/SIGQUIT actions a parent
  thread's `system()` saved; it only resets the count (`set_if_differs!`). The child keeps the dispositions `fork`
  copied (ignored). Test: `s18_fork_reset` system phase, new exit 70 (child does not start with both ignored; the
  parent now waits for both to be ignored before it forks). The reference passes 70 (probe below).
* **(a2) Difference** (#11112): `docs/differences.d/behaviour/system-in-a-fork-child-while-another-parent-thread-is-in-system.md`
  (D-18.5): the child counts no `system` call, so its own `system()` ignores SIGINT/SIGQUIT while it waits; the
  reference's child still counts the parent's call. No compat flag: no program is known to rely on it (the row says
  so). Test: the existing system phase check 79. D-18.5 and D-18.6 amended.
* **(b) Stacks**: new `stacks phase` in `s18_fork_reset`: a SIGEV_THREAD timer on a caller-supplied stack
  (`pthread_attr_setstack`, a static 256 KiB buffer) whose callback is blocked on a semaphore across the fork; the
  child arms a one-shot timer with the same attributes and must get its notification (`alarm(30)` hang guard). Plant
  `stacks-mark-missing` (`ResetLock::new(0)` in stacks.rs).
* **(c) Thread caches** (#11111): decided **keep**. `thread::after_fork_caches` and `fork::USED_THREAD` (and its
  `mark_used` on every thread creation) are removed; the child keeps CACHE/CACHE_BYTES/DEAD as copied.
  `fork::tests::every_reset_is_gated` now counts >= 8 gated steps (one step removed, not a loosened bound). D-18.6
  states it; D-X.235's list of `mark_used` callers drops thread creation. Test: new `threads phase` (a child of a
  process whose thread ended: its first default thread must not grow VmSize by a whole stack); plant `caches-reset`.

## Measurement for (c) (mei, probe ~/work/FORK-CHILD-FOLLOWUPS/cache.c, static link, n = threads the parent joined)

| child of a parent with cached mappings | reset (next 7ae60b5bd) | keep (this branch) | reference |
|---|---|---|---|
| child VmSize before its first thread (n=4/8) | 44,504 kB | 44,504 kB | 35,468 kB |
| first thread: VmSize growth | +8,264 kB | +0 | +0 |
| first thread: new mappings (maps lines) | +2 | +0 | +0 |
| first thread: minor faults | 12 | 11 | 12-13 |
| first thread: user instructions | 1,254 | 1,352 (+98: zeroing the reused TLS/key parts) | 2,332 |
| first thread: user+kernel instructions (3 runs, noisy) | 166k-184k | 157k-160k | 182k-184k |

Reset left up to CACHE_MAX (40 MiB) of copied mappings mapped and unreachable and mapped a new 8 MiB one; keep reuses
one (no mmap/mprotect). The +98 user instructions are the reuse path's zeroing, outweighed by the saved syscalls.

## Reference probes (mei, host C library, dynamic; ~/work/FORK-CHILD-FOLLOWUPS/{stk,spn,thr}.c, one phase each)

stacks phase 0 (6/6), threads phase 0 (3/3), system phase 79 (3/3: passes the new check 70, fails 79 as #11112 ruled).
libniji (static, this branch): all three phases 0 (3/3) and the full program rc 0.

## Not done / open

* A DEAD entry caught mid-exit at the fork keeps a nonzero TID word in the child and stays listed (skipped by each
  sweep): one mapping per such thread, as before (the old reset dropped the whole list). Not followed.

## Jobs (mei)

Code head 8dfeafe94 (later commits: handoff/ and the release note only).

* `fork-child-followups-gate`: affected --run (direct tier, 184 targets + 67 conformance programs), rc 0: 10,153
  passed, 0 failed; conformance 67 passed.
* `fork-child-followups-plants`: handoff/FORK-CHILD-FOLLOWUPS-plants.txt, 3 of 3 CAUGHT (sig-restore: system phase
  status 70; stacks-mark-missing: stacks phase status 114, the alarm guard; caches-reset: threads phase status 105).
* `fork-child-followups-counts` vs `fork-child-followups-counts-base` (baseline on next 7ae60b5bd;
  ~/work/FORK-CHILD-FOLLOWUPS/counts.sh): fast and release, every lbss/data pad: fork 5, forkmt 7, forkmt-parent 4
  both ways (FORK_BOUND, FORK_MT_BOUND hold); `.data1+.bss` bin 11,768 / 12,288 both ways.
* precheck GREEN on the code head before the gate.

## Exact next step

Land.
