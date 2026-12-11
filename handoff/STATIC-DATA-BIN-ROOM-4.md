# STATIC-DATA-BIN-ROOM-4: the threaded fork measured and held; fork's lock words as a named cluster

**Branch** `task/static-data-bin-room-4` (continues `task/static-data-bin-room-3`; not merged with next, which is 54
commits ahead: no merge was named). Build role mei:~/w/s3 (Skylake-SP). Earlier legs: handoff/STATIC-DATA-BIN-ROOM-3.md.

## Done (review CR-STATIC-DATA-BIN-ROOM-3-R1 blocking 1)

* **Measured the threaded fork.** `page_faults.c` gains `forkmt` (a fork child's faults with a second thread parked
  in `read`, so `fork::lock_all`/`unlock_all` run) and `forkmt-parent` (the parent's faults over the same fork).
  `init_data_clusters_hold_at_every_text_phase` counts them at every `lbss` and `data` pad against two new exact rows,
  `FORK_MT_BOUND` and `FORK_MT_PARENT_BOUND`. The modes are traced at build (regen.sh, fork tier, followed into the
  child: the tracer cannot follow a parent past a fork) and have a 2-window budget in WINDOW-BIN-BYTES, as `fork` has.
* **Numbers** (mei, fast and release, all 6 pads identical; logs mei:~/work/STATIC-DATA-BIN-ROOM-4/):
  | tree | fork child | forkmt child | forkmt parent | `.data1+.bss` bin |
  |---|---|---|---|---|
  | chain base 949081c67 + probe (`before`) | 5 | 7 | 4 | 12,232 / 12,288 (headroom 56) |
  | lock words at the end of the start tier (`after`) | 5 | **8** | **5** | 11,768 (headroom 520) |
  | lock words after the thread group (`after2`, this head) | 5 | 7 | 4 | 11,768 (headroom 520) |
  So the review was right: off the start-up pages, the lock words cost a threaded fork one fault per side.
* **By construction:** `startup-state.list` has a named `cluster fork` ... `cluster start` group right after the
  initial thread's words: `fork::USED`, `fork::FIRST`, and lock_all's seven lock words (ATFORK_LOCK, POPEN_LOCK,
  SHELL_LOCK, thread::RECYCLE, setxid::SERIAL, time_compat::LOCK, process::ENV_LOCK), each with why every fork
  touches it. ENV_LOCK and time_compat::LOCK left the first-call tier (they're now in `.data1`, which the localtime
  trace accepts). The parser (`xtask/src/coldbss.rs` `declared`) accepts one `cluster fork`, closed by
  `cluster start` or `cluster first-call`, and requires a reason in it. D-X.235 says this and names the new test.
* **#498 (fork tests per USED subsystem), partly:** `s18_fork_reset` now also uses a SIGEV_THREAD `mq_notify` in
  every process it forks from and in every child (plant `mq-mark-missing`).
* **#498, leg 2 (3baa69131):** `s18_fork_reset` gains a system phase (fork while another thread is inside
  `system()`, blocked in its shell; the child's own `system("exit 3")` returns 3 and leaves SIGINT's action as it
  found it: plant `spawn-mark-missing`, both locks `ResetLock::new(0)`) and a syslog phase (fork while another thread
  holds syslog's lock, its LOG_PERROR copy blocked on a full stderr pipe, seen in /proc/self/task/<tid>/syscall; the
  child's `closelog()` must not hang: plant `syslog-mark-missing`, the `mark_used` in `used()` removed). Probed on the
  host C library: the system phase passes there (the check is written to hold whichever SIGINT action the child
  starts with); the syslog phase is libniji's documented behaviour (log_compat: the child frees the lock).

* `init_startup_data_accesses_are_in_the_data1_cluster` traces every probe mode for start-up statics outside
  `.data1`; the threaded modes create a thread (first-use state kept out of the bin by D-X.235), so they're listed
  as `THREADED_PROBE_MODES`, held by the FORK_MT bounds instead.

## Jobs (mei)

* Code head 3baa69131 (leg 2): `static-data-bin-room-4-gate3` (affected --run, green) and
  `static-data-bin-room-4-plants3` (rc 1: 5 CAUGHT, spawn-mark-missing SURVIVED; see the exact next step).
* Earlier code head 6afe896c7: `static-data-bin-room-4-gate2` (affected --run, green; holds the FORK_MT bounds),
  `static-data-bin-room-4-plants2` (handoff/STATIC-DATA-BIN-ROOM-4-plants.txt, 4 of 4 CAUGHT).
* Counts (SUPERSEDED as jobs, rc 1: the clusters test panicked on the bounds table row spacing after printing every
  count; fixed in f39dc2207): `static-data-bin-room-4-after2` (96be4c21a, same library code and list) and the base
  column `static-data-bin-room-4-before4` (949081c67 + the probe, trace and budget commits); logs on mei in
  ~/work/STATIC-DATA-BIN-ROOM-4/.
* Superseded: `-gate`/`-plants` (f39dc2207: STARTUP-DATA-KEYS named the new modes; plants 3 CAUGHT + 1 caught
  without its message, both fixed), `-before`..`-before3` (trace set and window budget missing), `-after` (cluster
  at the end of the start tier: 8/5), `-step0`, `-lint`.

## Open

* **#498, the rest:** no behavioural test yet for thread caches (USED_THREAD: `thread::after_fork_caches` empties
  CACHE/CACHE_BYTES/DEAD; lead: parent leaves dead/cached threads, child creates and joins threads in a loop, find
  what a stale DEAD entry breaks in the child) or stacks (USED_STACKS: `stacks::after_fork_child` clears
  OCCUPANTS/COUNT/QUEUE/SERVICE/WORK; lead: the registry's service thread is not inherited, so find a child-side
  call that needs it). The guard `every_reset_is_gated` still catches a removed setter.
* **Spawn, a difference without a row (pre-existing, RULING NEEDED):** libniji's fork child of a parent whose other
  thread is inside `system()` gets SIGINT/SIGQUIT back to the saved actions (spawn.rs `after_fork_child`, D-18.5);
  the host C library's child keeps them ignored (probed on mei, leg 2). No differences row or compat flag exists.
  The new test holds both behaviours.
* **Merge:** the branch conflicts with origin/next (175 commits behind at leg 2); no merge is named (RULING NEEDED).
* Review notes left as notes (the brief said nothing else): comment rot in aio.rs `after_fork_child` and
  gai_async.rs (the removed `used` parameter), USED_SPAWN's doc (lock_all sets it too), every_reset_is_gated's
  textual matching and `gated >= 9`, 120-column wraps in fork.rs.

## Do not redo

Putting the fork cluster at the end of the start tier (measured 8/5); raising the bin's page count; the `.bss`-head
placement (#10690).

## Leg 3 (refresh 2, 2026-12-11 ~16:27Z): no code change

Started with 38 minutes left before the run's deadline (17:05Z), too few for the spawn fix plus a re-plant and a
re-gate. Per the wall-time rule it started no job and only recorded this. Code head is still 3baa69131
(gate3 green, plants3 rc 1, spawn-mark-missing SURVIVED). The exact next step below is unchanged and still the
first thing to do.

## Exact next step

**Leg 2 ended with gate3 green and plants3 rc 1: `spawn-mark-missing` SURVIVED** (5 CAUGHT, syslog included). Why:
without the reset, the child inherits SHELL_USERS 1, so its own `system()` counts 1 -> 2 -> 1, never saves or
restores, and SIGINT ends as it began (as on the reference). Fix first: in the child, install a SIGINT handler that
sets a flag, then `system("kill -INT $PPID; exit 3")`; with the reset, `system()` ignores SIGINT meanwhile (flag
unset); without it nothing is ignored (flag set). Probe the reference's child first (`spawn_phase` alone, as leg 2
did with a sed-made `main` in mei:~/work/STATIC-DATA-BIN-ROOM-4/probe). Then rerun plants and gate on the new head.

Then: the two remaining #498 tests above (thread
caches, stacks), each with a missing-mark plant (`ResetLock::new(0)` or the `mark_used` call removed), run through
`cargo xtask affected --only conformance:s18_fork_reset --with-exports --run`, then re-gate and re-plant.
