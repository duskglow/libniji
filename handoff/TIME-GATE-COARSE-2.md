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
