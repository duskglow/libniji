# AIO-SUSPEND-SIGNAL(-4): aio_suspend and signal handlers

Branch `task/aio-suspend-signal-4` (on `task/aio-suspend-signal-3`, base 8229f8135; next has moved on: not
merged here, the train merges). Role keke:~/w/n1. Decision: D-11.13 (rewritten in leg 3).

## Decisions in force (coordinator #11642, #11689)

- The library keeps next's wait: `aio_suspend` checks its list, then one timed `FUTEX_WAIT_BITSET` on the
  completion counter through `CP` (a cancellation point). The kernel ends it with EINTR when a handler runs,
  also with SA_RESTART (a timed futex wait is never restarted). No handler entry, table, install lock,
  handler count, interruptible window or restorer change (legs 1-2, all removed in leg 3).
- Leg 3's one library change: the sleep goes through the cancellation window (`sys::futex_wait_until_cp`).
  LOCAL; the shared fix (a cancellable CP futex wait for wait ops) is recommended as a story.
- A handler that runs before the sleep does not end the call, as in the reference (probed in leg 3: one bare
  `futex(FUTEX_WAIT_BITSET_PRIVATE, abs timeout)`, no rt_sigprocmask or ppoll). s11_aio_listio checks 24 and
  44 were dropped with their plants (coverage cut accepted, #11642); 31 and 35 kept.
- The premise's flake came from the test. kick() in `crates/core/tests/oracle/aio_diff.c` sends SIGUSR1 only
  once the main thread is parked (leg 3). Leg 4 (#11689, review CR-AIO-SUSPEND-SIGNAL-3-R3 blocking 1): the
  SA_RESTART case's timeout goes from 600 ms to 30 s, longer than kick's 100 ms delay plus its 20 s hang
  guard and inside the section's 60 s alarm, so no wall-clock limit decides the line. Record
  (`spec/behaviour/aio.glibc.txt`) label and aio.md "Timing" updated to match. No library change.

## Evidence (leg 4, keke)

- `aio-suspend-signal-4-gate-1` on 1be5b2260 (code of the final head; later commits are handoff/ only):
  direct tier (niji::aio_products, static, clippy) ok.
- `aio-suspend-signal-4-plants-2`: timed-restart (the timed wait restarted after a handler) CAUGHT
  on f11eeb455 (one line differs, io_uring), baseline ok.
  plants-1 (superseded): WARN-NO-MSG, rc 1 with one differing line on io_uring; its `msg:` named the
  per-line text, which is on the test's stderr and not in the plants log.
- `aio-suspend-signal-4-repeat-idle` on 1be5b2260 (`affected --run --repeat 20 --only niji::aio_products`,
  load 1-11 of 60 threads): 20 of 20 passed.
- `aio-suspend-signal-4-repeat-loaded` on f11eeb455 (the same, 64 spinners added): 20 of 20 passed;
  1-minute load 59.5 at the first run, 67-82 during the runs (15-minute load up to about 69), 60 threads.

## Open / not done (not this leg: the ruling said nothing else)

- Review notes not blocking, left open: the CP kernel's `futex` is the plain call (the shared cause; one
  remaining caller, lio_listio's untimed wait, aio.rs); the aio.rs module doc still says lio_listio(LIO_WAIT)
  is a cancellation point; sys.rs `futex_wait_until_cp` returns a raw ECANCELED with no request due to the
  caller; s11_aio_listio mode 1 calls pthread_cancel from a SIGSEGV handler; no repeat run recorded for the
  final s11_aio_listio program.
- `aio.rs` on next changed since the base: this branch's doc line, import and wait call may need a merge.

## Exact next step

Review. Nothing to redo: no handler wrapper or window (rulings #11625, #11634, #11642).
