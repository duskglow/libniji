# STATIC-DATA-BIN-ROOM-2: the fork child reads only the state of what the parent used

**Branch** `task/static-data-bin-room-2` (STATIC-DATA-BIN-ROOM's code eb1fe5832 + record b8f6b27b2, then this leg's
change). Build role keke:~/w/n4, synced with `--base origin/next` (the parent story has not landed: the gate covers
its change too).

## Done (leg 2)

* **D-X.235** (ruling #10721, extending the pillar `fork::USED`, D-18.8). New bits USED_THREAD, USED_STACKS,
  USED_TIMER, USED_MQUEUE, USED_SYSLOG, USED_SPAWN beside AIO/GAI/CONTEXT. Correct by construction: every lock a
  child resets (timer, mqueue, stacks, aio, gai, spawn's POPEN/SHELL) is a `fork::ResetLock`, whose `lock`/`lock_raw`
  sets the subsystem's bit before taking it (condvar waits use `held()`). First-use paths without such a lock mark
  directly: `thread::create_inner`, syslog's `used()` accessor (openlog/closelog/vsyslog), `getaddrinfo_a`,
  makecontext. `child_reset(used)` runs each step under its bit; always-run: the thread's own descriptor
  (`thread::after_fork_child`, now without the caches, which moved to `after_fork_caches`), stdio, NSCACHE,
  `__libc_single_threaded`.
* `USED` is read in the child (a bit another thread set before the clone is seen). `fork::USED` and `fork::FIRST`
  (12 bytes) stay on the start-up page: off it the child faulted 6 > FORK_BOUND 5 (gate3). time_compat::LOCK joined
  the first-call cluster (localtime touches it). ATFORK_LOCK, ENV_LOCK, setxid, RECYCLE: only `lock_all` reads them.
* The guard: `fork::tests::every_reset_is_gated` (boundary lib unit test) parses `child_reset`: a step outside the
  always-run list without a `if used & USED_X != 0` gate fails, and so does a gating bit that no
  `ResetLock::new(..USED_X)` / `mark_used(..USED_X)` in the crate sets. One setter per bit, so a removed mark is
  caught (syslog's three marks became one accessor for that).
* The whole fork tier (54 entries, "The fork child's state" block) left `crates/libc-so/startup-state.list`.
* keke: clippy and `cargo xtask static` clean (on 0052e8b2e+imports fix); guard test passes.

## Jobs (keke) on the final head

* `static-data-bin-room-2-gate5` (gate3 on f29310b1f superseded: 3 products failures, fixed in e002402f8): `affected --run`, base origin/next (275 targets, 165 conformance programs, 1 lib).
* `static-data-bin-room-2-plants3` (plants on f29310b1f: 6 of 6 CAUGHT): handoff/STATIC-DATA-BIN-ROOM-2-plants.txt, 6 plants (4 guard, 2 behavioural on
  conformance s18_fork_reset).
* `static-data-bin-room-2-counts3`: after the gate: `cargo xtask so` + `init_data_clusters_hold_at_every_text_phase`,
  fast then release (`NIJI_FULL_PROFILE=1`); logs ~/work/STATIC-DATA-BIN-ROOM-2/{so,clusters}-{fast,release}.log.

## Numbers

Before (ddc39b6bb): fast bin 12,168 of 12,288 (headroom 120), `.data1` 12,208 (headroom 80); release bin 12,168
(parent's job static-data-bin-room-startup2); FORK_BOUND =5 both profiles. After: see the counts job (RESULTS below).

## Open / not covered

* No behavioural test catches a missing mark for thread caches, stacks, mqueue, syslog or spawn locks (a lock held
  by another thread exactly at fork); the guard catches a removed setter, s18_fork_reset covers timer/aio/gai.
* FORK_BOUND is exact (`=5`): if the counts read lower, lower it in hot_text_bounds.tsv.

## Do not redo

Raising the bin's page count; declaring strcmp_rescans into `.data1`; the `.bss`-head placement (#10690, withdrawn).

## Exact next step

Write the D-X.235 record (section below); read gate5, plants3, counts3 (counts3 waits for gate5); fix what the gate or plants name; record the counts' after-numbers here and in the report.

## Decision record still to write (handback-check: the table is train-generated)

On keke after the jobs: `cargo xtask records new decision D-X.235`, with this text (from the reverted row):

| D-X.235 | **A `fork` child resets only the subsystems the parent used, so their state needs no start-up page** (STATIC-DATA-BIN-ROOM-2, 2026-12-11; ruling #10721). Every `child_reset` step but the always-run ones (the thread's own descriptor, the streams, the name-service cache, `__libc_single_threaded`) sits behind a `fork::USED` bit (D-18.8): a subsystem's lock is a `fork::ResetLock`, whose `lock` sets the bit, or its first-use path calls `fork::mark_used` (thread creation, `openlog`/`syslog`/`closelog`, `getaddrinfo_a`, makecontext). The pillar's own words, `fork::USED` and `fork::FIRST` (12 bytes, read by every fork), stay on a start-up page; the lock words are read only by `lock_all` (threads present), and `time_compat::LOCK` joined the first-call cluster (`localtime`), so the rest of the fork tier (timer, mqueue, aio, gai, spawn, stacks, thread caches, syslog, env and setxid locks) left `startup-state.list` for ordinary `.bss`. Enforced by `fork::tests::every_reset_is_gated` (an ungated step, or a gating bit nothing sets, fails). Why: the fork tier filled the static start-up bin with state no start writes; a child of a process that used none of these subsystems reads none of it. Numbers: handoff/STATIC-DATA-BIN-ROOM-2.md. |
