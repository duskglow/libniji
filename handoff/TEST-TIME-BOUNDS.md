# TEST-TIME-BOUNDS: elapsed-time bounds in tests go through `spectest::elapsed`

Branch `task/test-time-bounds`. Decision D-X.236 (records/decisions/D-X/D-X.236.toml). Plants:
handoff/TEST-TIME-BOUNDS-plants.txt.

## What is in force
- `spectest::elapsed` (crates/spectest/src/elapsed.rs): `assert_not_before(what, since, min)` and
  `Took::assert_not_before` (not too early, wall clock); `Span::start()` then
  `end()` or, in a poll loop, `took()`, and `Took::assert_within` / `assert_between` (not too late: wall time minus
  the followed threads' schedstat run delay, capped at the wall time they did not run). `this_thread()` gives a tid.
- One CPU-wait reading: `spectest::elapsed::{group_tasks, full_total, schedstat}`; the plants clock
  (xtask/src/plants/clock.rs) reads through them (xtask depends on spectest). `group_tasks` also returns the group's
  allowed CPU count. `elapsed::Waits` is the tests' (calling-thread) delta; the clock keeps its own per-thread carry
  (`poll`) and per-CPU-share `charge` (D-X.238, landed on next as PLANTS-CLOCK-MT, kept as is in the merge).
- A span follows the calling thread only (coordinator note 10:49Z, #10855). With one thread the run delay is exact.
  Summing several threads' waits under `Waits`'s cap credits a wait only while no followed thread runs; a
  multi-threaded bound would need the clock's `poll`/`charge` moved into spectest and a first-sample baseline (the
  clock carries a thread's whole booked delay from its first sample, wrong for a long-lived test thread). The
  first head (78abbb5c2) let s16_4_g_1 follow the DNS server's thread too; that was taken out. Not the whole process
  either: other tests share it, and their waits would let a sleeping hang pass on a busy host.
- `support/timeout.rs` lost `assert_within`/`assert_within_at` (load-scaled). Those sites moved to `Took::assert_within`
  at base x 2 (the old scale floor, so an idle host keeps the same bound). `limit`/`deadline`/`secs` stay as hang
  guards.
- `cargo xtask time-bounds` (also in `cargo xtask static`, xtask/src/time_bounds.rs) fails on an assertion whose
  compared arguments read `.elapsed()`, `duration_since(` (not `UNIX_EPOCH`), `Instant::now() -`, a `Took`'s `.wall`,
  or a `let` name bound to one of those. It scans `tests/` of every crate and of xtask (357 files). `ALLOW` is
  empty: no site needs raw wall time.

## Sites moved (file: bound, form)
Not too late (`Took::assert_within` / `assert_between`, counted time):
- core s16_nameservices_clauses s16_4_g_1: one timeout 0.9..2.5 s (between); two attempts 1.9..3.5 s (between).
- rt core_contracts: futex wait to deadline 40 ms..10 s (between); `eventually` poll guard 20 s and wake loop 20 s
  (within, `took()`).
- boundary strto_internal_group: 100k separators 5 s.
- core sigev_thread: six notification-lateness bounds 1500/250/500/1500/500/1500 ms (calling thread only; the
  notification thread's waits are not counted, which errs strict).
- core s26_syslog_clauses: slowest send 60 s; lost message 120 s (was 60 s x load scale).
- core s14_search_clauses: GLOB_BRACE 10 s (5 x 2); prefix removal, suffix removal, unclosed bracket 240 s (120 x 2).
- core regex_budget_time: one budgeted call 120 s (60 x 2). core wordexp_budget_time: wordexp and arith per input,
  suffix removal: 60 s (30 x 2).
- mathtools funcs: n evaluations within n ms (was a raw `per < 1000 us`).
- boundary appendix_a_primitives: the child's `quick` (< SYNCED_GO_TIMEOUT_MS / 2) on counted time (exit code).

Not too early (`assert_not_before`, wall): boundary s16_nameservices_symbols gai_suspend 45 ms; s17_users_symbols
lock_passwd 300 ms; s23_time_symbols nanosleep 15 ms x2, sleep 1 s, usleep 20 ms, usleep 1 s; core
s17_users_clauses lock_file 250 ms, update waited 100 ms; s23_time_clauses usleep 50 ms; s11_lowio_clauses
aio_suspend 45 ms; rt pthread_sync timed lock 25 ms.

Left as they are, each not an asserted bound on raw elapsed time:
- An assertion that applies only when little wall time has passed (the library's check interval reads the wall
  clock): core s23_time_clauses (tzset, `loaded`), s07_locale_clauses (`start`), boundary reload.rs (`checked`), C
  oracle nscache_check.c (`took < 900`).
- Not-too-early wall checks that become a child's exit code: core s23_time_clauses alarm/usleep probes.
- crates/core/tests/support/timeout.rs (#10855): its load-scaled `assert_within`/`assert_within_at` are removed
  (sites above); `scale`, `secs`, `duration`, `limit`, `deadline`, `expired` stay as hang guards and watchdog
  messages, never a bound on how long an operation took.
- Hang guards: `timeout::limit/deadline/secs` users, and `while ... elapsed() < cap` loops (s25_ipc, s23_time,
  s11_lowio, regex_reentry, regex_dfa_signal_fork, s24_system, s18_processes, rt core_contracts).
- Timing reports (`eprintln!`), and clock readings against `UNIX_EPOCH`.

## Proof
- Plants `hang-10x` (the UDP deadline x10) and the unmutated baseline both run under
  `~/work/test-time-bounds/underload.sh` on keke: one `sh` spinner per CPU of the job (`nproc`), s16_4_g_1 five
  times. The baseline passing is the "passes under load" proof; the mutant must fail with "one timeout: took ...
  over its bound". A call that never returns is not the helper's to catch (the bound is checked after the call
  returns): the harness watchdog catches it (nextest slow-timeout; plants' counted limit).

## Not to redo
- Do not follow the whole process's threads (see above). Do not put back the load scale for a bound on how long an
  operation took.

## Merge with next (TEST-TIME-BOUNDS-3)
Branch `task/test-time-bounds-3` (from `task/test-time-bounds-2` 29c86a1fb), merge commit 60bc86bf6 with origin/next
86be3485a. Conflicts: xtask/src/main.rs (both sides added a static check: `safe-statics`, `time-bounds`; list of 50)
and xtask/src/plants/clock.rs (next's D-X.238 charge taken unchanged; its `full_total`/`group_tasks` come from
spectest, whose `group_tasks` took next's CPU-count return; the mask union uses get_mut/push for spectest's lints).
Plants: handoff/TEST-TIME-BOUNDS-3-plants.txt (next's `affinity-ignored` retargeted at the moved code, two on the
union, and TEST-TIME-BOUNDS's plants again). `time-bounds` scans 361 test files on the merged head, none raw.
Gate and plants (10/10) passed on 0f6c8bb52; next then moved 112 commits (new static checks `mode-reads`,
`alloc-grant`), so a second merge, 378bfc372, conflicted only in main.rs (list of 52); gate and plants rerun there.

## Next step
None for this story beyond landing. A possible follow-up: let a test name a thread created during the span (the
SIGEV_THREAD notification thread) so its waits count too.

## Merge with next (TEST-TIME-BOUNDS-4)
Branch `task/test-time-bounds-4` (from `task/test-time-bounds-3` c0c527675, the coordinator's D-X.236 text fix). Clippy
and static were green on c0c527675 before merging. Two merges, each conflicting only in xtask/src/main.rs (no other
file changed on both sides):
- 1dc486421 (next 3a05e4b2b): next added `memo-sites`; both kept, list of 53. Gate (14447 passed, 0 failed) and plants
  (10/10) passed there: keke test-time-bounds-4-gate, test-time-bounds-4-plants (superseded by the second merge).
- 77cd6216b (next 4a90a3e8e): next's list is now one entry per line, sorted, a Vec (XTASK-STATIC-LIST-LINES-2);
  `time-bounds` added in its sorted place after `test-coverage`. main.rs now differs from next only by the branch's
  mod line, dispatch arm and list entry, so a later check added on next should merge without a conflict.
  Precheck GREEN; gate and plants (same file, handoff/TEST-TIME-BOUNDS-3-plants.txt; `lint-raw-*` exercise the
  re-registered check) on keke: test-time-bounds-4-gate2, test-time-bounds-4-plants2.
Next step: none in this chain beyond landing.
