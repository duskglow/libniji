# AIO-SUSPEND-SIGNAL(-3): aio_suspend and signal handlers

Branch `task/aio-suspend-signal-3` (continues `task/aio-suspend-signal-2`), base 8229f8135 (next has moved
on: not merged here, the train merges). Role keke:~/w/n4. Decision: D-11.13 (rewritten this leg).

## Decisions in force (coordinator #11642, accepting this run's challenge)

- The library keeps next's wait: `aio_suspend` checks its list, then one timed `FUTEX_WAIT_BITSET` on the
  completion counter through `CP` (a cancellation point). The kernel ends it with EINTR when a handler runs,
  also with SA_RESTART (a timed futex wait is never restarted). The handler entry, handler table, install
  lock, handler count (ThreadBlock 0x12c), interruptible window and restorer changes of legs 1-2 are all
  removed.
- The one library change: the sleep goes through the cancellation window (`sys::futex_wait_until_cp`,
  `call::<true>(nr::FUTEX, ..)`). On the base it was no cancellation point at all: the `CP` kernel's `futex`
  is the plain call for every op, so a thread cancelled while asleep returned -1 EINTR (FAIL 31 red on the
  unmutated baseline in plants-2). This is LOCAL; the shared fix (a cancellable CP futex wait for wait ops
  only, which would also fix the untimed LIO_WAIT sleep) is recommended as a story.
- A handler that runs before the sleep (or between a wake-up and the next sleep) does not end the call. The
  reference does the same. Black-box probe (strace, kernel 6.8): its call is one bare
  `futex(FUTEX_WAIT_BITSET_PRIVATE, abs timeout)` on a stack word, with no rt_sigprocmask and no ppoll.
  Built against it, the leg-2 program fails FAIL 24 (fault-driven handler before the sleep) 3/3 with
  EAGAIN after the timeout, and FAIL 44 (ptrace signal on the syscall instruction) in the run that finished.
  Closing the window would need ppoll/pselect with signals blocked over the check: a descriptor per waiter
  and a registry lock that has to survive fork. Not worth it (D-11.13).
- Checks 24 and 44 and their plants are dropped (a coverage cut the coordinator accepted, #11642). Checks 31
  (cancel asleep / before the sleep) and 35 (SA_RESTART handler asleep) are kept. They now use plain
  sigaction, finite timeouts (2 s before the fault, 30 s asleep: a regression prints FAIL instead of
  hanging) and restore SIGSEGV. The whole program passes 5/5 built against the reference.
- The premise's flake (aio_products: SA_RESTART, 600 ms, kick at 100 ms) came from the test. kick() in
  `crates/core/tests/oracle/aio_diff.c` now also waits for the main thread to be parked (the file's
  existing `task_parked`) before it sends SIGUSR1.
- Also removed: the s20_pthread_kill restorer checks, the differences row and the release note of the
  wrapper design (all of them described the removed code).

## Evidence

- keke `aio-suspend-signal-3-gate-3` on 3805f6b90 (final code; gate-2 on e0d181e13 before the line wrap: direct tier, including aio_products, s11_lowio_clauses
  and conformance s11_aio_listio): 17/17 suites, 10944 passed, 0 failed; conformance 56/56.
- keke `aio-suspend-signal-3-plants-4` on 3805f6b90 (and plants-3 on e0d181e13): 2/2 CAUGHT by message (intr-restart -> FAIL 35,
  not-cancel-point -> FAIL 31), baseline green. Superseded: plants-1 (refused: '|' inside a lit pattern),
  plants-2 and gate-1 (head before the cancellation fix; baseline FAIL 31; gate-1 was ended by me).

## Open / not done

- lio_listio(LIO_WAIT) has the same handler window (consistent with the decision), and its untimed sleep is
  not a working cancellation point (the CP futex gap above).
- The leg-1 repro's exit 1 after main returned 0 (a pipe aio_read finishing at exit) was never rerun.
  A separate story is recommended if it still matters.
- `aio.rs` on next changed a lot since the base (133 lines). This branch's doc line, import and wait call
  in aio.rs may need a small merge.

## Exact next step

Review. Nothing to redo: do not bring back a handler wrapper or window (rulings #11625, #11634, #11642).
