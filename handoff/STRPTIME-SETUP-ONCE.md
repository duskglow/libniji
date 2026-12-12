# STRPTIME-SETUP-ONCE: strptime's set-up, profiled; finish converts the date once

Branch `task/strptime-setup-once` (stacks on `task/ebc-derive-once-4`; head: see the report). Role keke r3.

## What the profile says (step 1)
- The premise (4870 instructions, set-up dominant) was measured on next before EBC-DERIVE-ONCE. At this branch's base
  (EBC-DERIVE-ONCE-4, keke Zen 1, cbench_time `strptime_iso`, static) the row is **1329.4 instr vs glibc 475.6
  (2.80x)**, cycles 609.8 vs 139.0 (4.39x).
- perf record, instructions:u, sorted by function and source line (1M calls):
  - `parse::strptime` with set-up and `finish` inlined, 42%. The set-up lines (facts unpack, `Scan`/`Acc` init) are
    about 3%. The rest is `finish`: `days_from_civil64`, `civil_from_days64`, then `jan1(cy)` again for the day of
    the year, `weekday`'s rem_euclid, and the copy of `Parsed` out (line 201, 6%).
  - `Scan::walk` 35% plus the `field` closure 14%: number reading, slice indexing, spills.
  - strlen (the two `strz` of input and format) 5%; the boundary (`timefmt::strptime`, export) 4%.
- The set-up is already derived once (EBC-DERIVE-ONCE: `Locale::time_facts`). No locale-only cost is left per call.
  The time zone is read only by `%s` (`Env::local`). Per the brief's rule, the remainder is the parse itself.
- One cycles finding, not changed: the facts unpack stores `eras` and `alt` as two bytes and then reads them as one
  16-bit load (`movzwl 0xe8(%rsp)` right after two `mov %sil/%al` byte stores). That is a store-forwarding stall. It
  is visible in cycles, not in instructions.

## The change
- `finish` takes year, month, day and day of the year from one `civil::civil_days64` call. It no longer computes
  `civil_from_days64` and then `days_from_civil64(cy, 1, 1)`. The values are the same: `civil_days64` is what
  `civil_from_days64` wraps.
- A year field's bound comes from `YEAR_MAX` (a const table) instead of `10i64.pow(digits) - 1`.
- Plants: handoff/STRPTIME-SETUP-ONCE-plants.txt, one per change, both on the `time::parse` unit tests.

## Measured (keke, Zen 1, cbench_time counts, static libniji)
- strptime_iso: 1329.4 -> **1277.6** instr/call (-51.8, -3.9%); glibc 475.6 (2.69x). Short of the 930 bar: the rest
  is the parse (see Open / next).
- Other cbench_time rows within 0.2 instr of the base (gmtime_r 204.1, timegm 381.2, strftime_iso 743.0,
  strftime_c 1074.9, mktime_new_york 762.7, localtime rows 380.7-394.1).

## Jobs (keke)
- strptime-setup-once-counts: the counts above (job script `prof.sh`: `cargo xtask bench --compare --counters
  cbench_time`); strptime-setup-once-base and strptime-setup-once-prof1 are the base counts and the profile.
- strptime-setup-once-plants: 2 CAUGHT (handoff/STRPTIME-SETUP-ONCE-plants.txt).
- strptime-setup-once-gate2: `cargo xtask affected --run --base origin/task/ebc-derive-once-4`.
- Superseded: strptime-setup-once-gate. Its 118 product tests failed with "the products are missing" because my
  counts job rebuilt target/niji in the same role at the same time. Run counts and the gate one after the other in a
  role.

## Decisions in force
- No second in-place C-text reader (coordinator, #10986): the input moves to the cursor only after TEXT-CURSOR lands.

## Open / next
1. **Follow-up brief, step 2 (owed; coordinator #10986): STRPTIME-CURSOR**, stacked on TEXT-CURSOR once it lands.
   "strptime/strptime_l read their input through TEXT-CURSOR's C-text source (`strz::Text`), not `strz`.
   `parse::strptime` takes `impl Source` (the `&[u8]` form becomes `pub(crate)`), and the return value is the
   cursor's `taken()`. The format stays whole (it is walked repeatedly and nested; one `Whole` reason row). getdate
   and getdate_r read DATEMSK lines as slices (a slice source). Bar: `strptime_tail200` and a T=4000 row flat (T=4000
   minus T=0 at most 2 instr). Remove the strptime rows from bench/waste/measure-sites.tsv. Plants: a cursor that
   reads past the match, and the return pointer off by one."
2. **The parse (not set-up)**, to reach the 930 bar. It needs its own story, a profile-first one:
   - `finish`: the copy of `Parsed` out and the `Option` repacking. Per call that is one `days_from_civil64`, one
     `civil_days64` and the weekday.
   - `walk`/`number`: about 640 instr for three numbers and two literals. Read the digits through
     `num::parse::read_integer` with a width-limited cursor (pillar 2, one engine) instead of the private
     loop.
   - The two-byte store and 16-bit reload of the facts (cycles).

## Do not redo
- Moving more set-up into the locale record: nothing locale-only is left per call.
