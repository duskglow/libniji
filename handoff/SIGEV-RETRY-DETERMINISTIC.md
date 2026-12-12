# SIGEV-RETRY-DETERMINISTIC: the timer retry tests check the schedule, not wall time

Branch `task/sigev-retry-deterministic`. Head: see the report json (`handoff/reports/SIGEV-RETRY-DETERMINISTIC.json`).

## What changed

- `crates/boundary/src/timer.rs` (selftest only): `SCHEDULE`, a 64-step ring of the timers' retry schedule. It
  records each retry scheduled after a refused notification thread (its delay, ns), logged right after
  `schedule_retry` in `deliver` and in the abandoned-notification path, and a 0 where `recovered` ends a timer's
  failure episode. Without `selftest`, `schedule_step` is an empty inline function, so the library behaves as before.
- `crates/boundary/src/selftest.rs`: `timer_retry_schedule()` returns (steps so far, the last 64 steps).
- `crates/core/tests/sigev_thread.rs`: `timer_notification_retried`, `timer_retry_back_off_ceiling_and_reset` and
  `timer_abandoned_notification_retried` have no elapsed-time asserts left. They check:
  - the delays (10, 20, ... 640 ms, then 1 s);
  - the reset after the start;
  - a second episode starting again at 10 ms;
  - no retry scheduled after a disarm, or by an attempt that a setting overlapped (steps 4 and 5).

  Waits end on the schedule or the call (`until`, a 60 s load-scaled hang guard), so a failure means "never
  retried" or "never delivered". Step 4 disarms right after the 1270 ms retry is scheduled (the next one is 1 s
  away), not on a 1770 ms sleep.

## Decisions in force

- The record is placed after `schedule_retry`, so a test that sees step N knows that retry's flag is already set.
- The third test (`timer_abandoned_notification_retried`) had the same 1.5 s bound with the same cause, so it was
  fixed too.

- Leg 2: clippy (`arithmetic_side_effects`) rejected `n - kept` in `timer_retry_schedule`. It is now
  `n.saturating_sub(kept)`, the same range because kept <= n (commit 3460940f2). Precheck on r1: GREEN.

## Results (keke r1, code tree of 3460940f2)

- Plants `sigev-retry-deterministic-plants-2`: 3 of 3 caught (no ceiling, no reset, retry never scheduled).
- Loaded repeat `sigev-retry-deterministic-repeat-loaded-2`: 20 of 20 passed. keke's load (60 CPUs), sampled every
  30 s, was 28.9 to 48.4 (0.5 to 0.8 per CPU). That is the host's normal load; the rules forbid load generators
  above half load. It is below the brief's bar of load >= core count.
- Gate `sigev-retry-deterministic-gate-2`: every test passed (6940 passed, 0 failed), but the gate ended FAILED. It
  could not append two step logs to target/affected.log ("No such file or directory") while plants ran in the
  same role. It was rerun on its own as `sigev-retry-deterministic-gate-3`: affected ok (8299 passed, 0 failed).
- Second repeat `sigev-retry-deterministic-repeat-idle`: 20 of 20 passed at load 22.6 to 47.8. keke was not idle
  during this run either; no quieter moment came before the hand-back.

## Open questions

- None about the code. keke did not reach the brief's "load >= core count" bar (see Results).

## Exact next step

- None if the hand-back is COMPLETE. Otherwise rerun the jobs the hand-back names on keke r1, which is synced at
  3460940f2. Plants file: keke ~/work/SIGEV-RETRY-DETERMINISTIC/plants.txt.
