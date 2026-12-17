# TIME-GATE-COARSE-2: the stale-answer tests prove "no check due" with the recheck clock

Branch `task/time-gate-coarse-2` (continues `task/time-gate-coarse`); head: see
`handoff/reports/TIME-GATE-COARSE-2.json`. Base of the first leg: `handoff/TIME-GATE-COARSE.md`.

## Done (CR-TIME-GATE-COARSE-R1)
- Blocking: `crates/core/tests/support/recheck_tick.rs` (`in_one_second`, `Window::open`/`inside`)
  is the one guard for the tests that assert a stale answer: an attempt counts only when
  `recheck::now` reads the same second at `open` (before the call that makes the check) and after
  the asserted lookups; otherwise it is run again (5 attempts). The first attempt always gets one
  interval of `recheck::SKEW_NS` inside its window, so every run takes the retry path. No `Instant`
  (rebind turns the TSC off); elapsed time only in the failure message, from the coarse clock.
  Users: s07 `language_flips` and `rebind` (`s7_7_c_3_rebind_unchanged`), s23 `s23_6_g_0`, boundary
  `reload` `tz_invalidate_reloads_a_changed_zone_file`. Each attempt sets its state up again with a
  changed value (new directory spelling, new `TZ` path spelling, a fresh zone-file copy), because
  the same value again is no change and would not check: the old retry loops of `language_flips`
  could not have passed on a retry.
- Notes: `csys/src/machine/rdtsc.S`, its `niji_csys.h` line and the gdb tracer's rdtsc hook removed;
  percall `time_zone.c` header and the `hot_text_products` assert message corrected; memo plant
  replaced by one that stops the memo expiring; `precise-clock` now has a msg pattern;
  `docs/arch-seams.md` row for the vDSO `time` (vdso(7): the aarch64 vDSO has no `time`).
- D-7.27 names the guard and the leg-2 plants file.

## Proof
- Plants `handoff/TIME-GATE-COARSE-2-plants.txt`: 6/6 CAUGHT by their messages (tgc2-plants3 on dca3ffbd5; tgc2-plants4 reruns them on the final head,
  d829c93b6). The four `guard-elapsed-*` put an elapsed-time guard (500 ms, coarse clock)
  back into the helper; the forced second makes each test's stale assertion fail.
- Flake check: `cargo xtask affected --run --repeat 200 --only s07_locale_clauses,s23_time_clauses,reload`
  200 rounds, 0 failures: 25 (tgc2-repeat2, head a26f5cb9f, the same test code but a lint
  attribute) and 38 (tgc2-repeat3, dca3ffbd5) under the gate's and plants' load, then 137
  (tgc2-repeat4, dca3ffbd5) alone. Each round runs the three whole binaries (`--only` has no
  test-name filter). tgc2-repeat5 runs all 200 again on the final head. Every round's first attempt crosses a forced second, so the retry path runs
  every time.
- Gate tgc2-gate4 (dca3ffbd5): 29/30 suites ok; the one red was
  `hot_text_products::init_dynamic_empty_main_stays_within_its_instruction_bound` (Haswell-EP
  DYN_START_RATIO "tighten": 12261 measured vs this base's row 13655). d829c93b6 takes next's
  tightened row (12262, 264ebc110) unchanged; gate tgc2-gate5 is the final head's gate.
- Do not run a repeat and the gate in one tree at once: both use `target/affected-steps/`; the
  repeat removed the gate's step log and gate3 marked products FAIL with 27/27 suites ok.

## Not done (coordinator ruling on #13353)
- TRUST-LOADER-OWNER-UNKNOWN review note: rename `unmapped_owner` to `owner_map` (three-way
  `OwnerMap`) and the read-loop comment at `time.rs:250` (a malformed or too-long line also settles
  the scan; D-X.1007's "treated as not owned" wording). That code is on next, not on this branch;
  the coordinator ruled: no merge here, a small follow-up after this lands.
- From the first leg, still open: booked timing; item 4 (`time()` 82 vs 47, `gettimeofday` 213 vs
  152 instructions, #13141).

## What not to redo
- An elapsed-time guard (Instant or the coarse clock) cannot prove "no check due" on a
  whole-second clock: plants `guard-elapsed-*` show each test catches it.
