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

## Open questions

- None. The repeat results and the load during the loaded run are in the hand-back.

## Exact next step

- Refreshed session: `~/bin/jobwait sigev-retry-deterministic-gate sigev-retry-deterministic-plants sigev-retry-deterministic-repeat-loaded` on keke (queued 01:45Z, code head 244dfc0a6); then start the idle repeat: `ssh keke '~/bin/jobrun --script ~/work/SIGEV-RETRY-DETERMINISTIC/repeat.sh sigev-retry-deterministic-repeat-idle test' < ~/work/SIGEV-RETRY-DETERMINISTIC/repeat.sh` (no load generators: rules forbid them above half load; report the sampled load of the loaded run, `grep "load average"` in its log; bar: load >= 60 on keke). Then precheck --jobs, fill head/jobs in the report json, handback-check, hand back. Plants file: keke ~/work/SIGEV-RETRY-DETERMINISTIC/plants.txt (3 plants: no ceiling, no reset, retry never scheduled).
