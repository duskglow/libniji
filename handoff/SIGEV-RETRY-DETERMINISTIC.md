# SIGEV-RETRY-DETERMINISTIC: the timer retry tests check the schedule, not wall time

Branch `task/sigev-retry-deterministic-2` (continues `task/sigev-retry-deterministic`). Head: see the report json
(`handoff/reports/SIGEV-RETRY-DETERMINISTIC-2.json`).

## Leg 3 (SIGEV-RETRY-DETERMINISTIC-2): the retries are paced again (review CR-...-R1, blocking 1)

- The review found that the tests checked the delays `back_off` chose but not that the helper waited them. The old
  `(6..=11).contains(&tries)` upper bound was the only guard, and it was dropped.
- `crates/core/tests/sigev_thread.rs`: a schedule mark is now `Mark { steps, at }`, with `at` taken before the step
  count is read, so every later step comes after `at`. `assert_one_episode(mark, what)` is called once the
  notification has run. It checks the schedule as before, and now also checks
  `assert_not_before(mark.at, sum of the episode's delays)`. The reason: each retry runs only once `now >= RETRY_AT`,
  and that is set by the attempt before it, so the start cannot come earlier than the sum of the delays. Step 1 also
  asserts that the 8th retry (which chose the 9th delay) came >= 2270 ms after the mark. These are lower bounds only,
  so load cannot fail them. The redundant `tries >= 9` is gone.
- Not done (review notes, not blocking; outside this leg's scope): SCHEDULE duplicates the TRACE ring; the `& 63`
  in selftest.rs; step 4's comment and its ~200 ms window; step 5's `[0]` stall window.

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

## Results, leg 3 (keke n1, commit 38024d525)

- Precheck: GREEN. Clippy and static were clean on the inherited head before any change.
- Gate `sigev-retry-deterministic-2-gate`: affected ok, 8299 passed, 0 failed. Two WARNs are on next's counts, not
  this test-only change: `init_short_programs` page faults 358 of 345, and window bin 0 headroom 148.
- Plants `sigev-retry-deterministic-2-plants` (5 of 5 caught; `handoff/SIGEV-RETRY-DETERMINISTIC-2-plants.txt`):
  - `retry-not-paced` (the reviewer's: RETRY_AT = now). The helper spins and records hundreds of steps, so it is
    caught by `schedule_since`'s "N schedule steps since the mark, only the last 64 kept". The leg-1 code already
    caught this plant; the review's "every assertion still passes" assumed exactly one step per attempt.
  - `retry-half-delay` (RETRY_AT = now + delay/2). The schedule is unchanged and nothing spins, so only the new
    lower bounds can catch it. They do, in all 3 tests: "the 8th retry came before it was due ... 1.138 s, before
    its 2.270 s", and "notified before its retries were due" in the other two.
  - The leg-1 plants still catch: no ceiling, no reset, retry never scheduled.
- Repeats (`cargo xtask affected --run --repeat 20 --only niji::sigev_thread`, script
  keke ~/work/SIGEV-RETRY-DETERMINISTIC-2/repeat.sh): `sigev-retry-deterministic-2-repeat-loaded` 20 of 20 passed at
  1-min load 41.8 to 65.2 on 60 CPUs (above the core count at its peak); `sigev-retry-deterministic-2-repeat-idle` 20 of
  20 passed at 39.9 to 54.7 (keke was not idle; no quieter moment came).

## Open questions

- None about the code.

## Exact next step

- None if the hand-back is COMPLETE. Otherwise rerun the jobs the hand-back names on keke n1, synced at the head in
  the report. Plants file: keke ~/work/SIGEV-RETRY-DETERMINISTIC-2/plants.txt.
