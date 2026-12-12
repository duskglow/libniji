# STRPTIME-PARSE: strptime's parse, profiled first

Branch `task/strptime-parse` (from origin/next a9379f1d3; head: see the report). Role mei s1 (Skylake-SP).

## Profile before any change (step 1)
Per-call counts, release products, `validation/percall/strptime.c` (new spec; C locale, zeroed tm per call), job
strptime-parse-base on origin/next code:

| case | glibc | libniji | ratio |
|---|---|---|---|
| strptime_iso `%Y-%m-%d` | 480 | 1336 | 2.78 |
| strptime_datetime `%Y-%m-%d %H:%M:%S` | 754 | 1949 | 2.58 |
| strptime_clf `%d/%b/%Y:%H:%M:%S %z` | 7431 | 17969 | 2.42 |

One call traced (`wl_trace.sh --list`, call 11). Each instruction is charged to the libniji source line that issued
it; core library code inlined into a line counts against that line:

| phase (strptime_iso, 1304 traced) | instr | share |
|---|---|---|
| fields: `number` digit loop, its `skip_space`, `Input::at` | 330 | 25% |
| finish: copy of the accumulator in (parse.rs:299) 84, body 71, civil maths 131 | 286 | 22% |
| entry: boundary (timefmt, strz windows, strnlen x2, strlen of the format, locale) | ~250 | 19% |
| `conversion` (validity, the out-of-line `field` closure, dispatch, `set`) | 176 | 13.5% |
| `walk` (per format character: space test, `%`, flags, width, modifier) | 170 | 13% |
| set-up (`Time::of`, facts, `Scan`/`Acc` init) and the retry loop | 83 | 6% |

- datetime (1916 traced): the same shape. Fields 641, conversion 373, walk 315, finish 286 (fixed).
- clf (17795 traced): the month name dominates. `%b` tries 48 candidates (4 month tables x 12) through `prefix`,
  decoding each character (`text.rs` 4158) and case-folding it through `wtrans` (`locale/mod.rs` 3435,
  `ctype.rs` 1196). The parse itself is under 10% of that row.

## The change (each step measured, all on release, against the origin/next counts above)
1. `finish` works on the accumulator in place (it took the ~260-byte `Acc` by value). A month and day of a known
   year lie in that year (day at most 31), so finish computes the weekday and the day of the year from one day
   count. There is no `civil_days64` round trip.
2. `walk` reads flags, a width and a modifier only when the character after `%` is not already the conversion
   letter.
3. The bounded-field loop tests the bound and the width before it reads the next byte. A full field reads no
   further. It is LOCAL (coordinator, #11759): no engine has the bounded-field grammar, which stops at a value
   bound and takes no sign. read_integer was not used.
4. The LC_TIME facts are read only for an `E`/`O` conversion. Set-up no longer stores two flag bytes that were
   then reloaded as one 16-bit word (the store-forwarding stall).
5. The bounded fields are read at one site (`Scan::bounded`, with `field_range` and `store`). The `field` closure
   was compiled out of line and paid a six-register prologue and its environment stores on every call.
- Steps 1-4: iso 1336 -> 1169, datetime 1949 -> 1700, clf 17969 -> 17719 (strptime-parse-m1).
- Step 5: iso 1129, datetime 1568, clf 17656 (strptime-parse-m2). Then a code-health split, the same code inlined.
6. The bounded-field loop runs over a slice of the known bytes (`Input::known_span`) and looks past them once,
   only when the field could go on. finish's month-and-day case takes the day of the year from a month-start
   table plus the leap test, so it calls `days_from_civil64` once instead of twice.
- Step 6: iso 1044, datetime 1466, clf 17489 (strptime-parse-m4).

## Measured (final head)
cbench_time counts (strptime-parse-counts2, mei, release, static) against origin/next (strptime-parse-basecounts):
- strptime_iso 1264.1 -> **971.8** instr/call (-292.3, -23%); glibc 475.4: 2.04x, 22 above the 950 bar.
- strptime_tail200 1260.1 -> 965.8 (no tail cost).
- Every other row within 0.1 instr of origin/next (gmtime_r 204.0, timegm 380.9, localtime rows 380.2-393.7,
  mktime_new_york 762.1, strftime_iso 742.6, strftime_c 1073.8).
- Per-call spec (dynamic libniji, strptime-parse-m4): iso 1336 -> 1044, datetime 1949 -> 1466 (1.94x),
  clf 17969 -> 17489.
- Plants: 7, all caught (handoff/STRPTIME-PARSE-plants.txt, strptime-parse-plants6). A new Drip case (a year whose
  digits straddle the first look) catches the bounded-field loop failing to record a look past the known bytes.

## Why not 2x yet: the profile (strptime_iso, step 5 head, 1099 traced; step 6 then took about 85 off the parse)
walk 178, number+Input::at 228, conversion 129, set-up 93+27, finish 80 + civil 90, boundary ~230 (timefmt 87,
strz windows 78, strnlen 34 for two windows of a 10-byte text, strlen of the format 11).
- The boundary's ~230 is a fixed per-call cost outside the parse. The C text is learnt in two windows: the first
  ends at a 64-byte group boundary, and FIRST_LOOK (32) asks for a second.
- `walk` still costs ~35 instructions per format character.

## Open / next
1. The boundary's second window for short texts (FIRST_LOOK against the 64-byte group, ~35 instructions): a
   strz/cursor story, not a parse one.
2. walk's per-character cost (~35): the conversion dispatch and the literal match.
3. clf's month names: 48 `prefix` calls, each decoding and folding through `wtrans`. Folding an ASCII byte without
   a decode (a `Source`/text hook) is the lever there (~10k instructions of that row).

## Jobs (mei)
- strptime-parse-base, strptime-parse-basecounts: the origin/next counts. strptime-parse-trace0: the traces.
- strptime-parse-m1, -m2, -m4: unit tests, per-call counts and traces after each step.
- Final head: strptime-parse-gate4 (4451 passed, 0 failed), strptime-parse-plants6 (7 caught),
  strptime-parse-counts2.
- Superseded: strptime-parse-gate, -plants (killed: the head changed); -plants2, -plants3 (REFUSED: a pattern held
  the plants field separator, a bar); strptime-parse-gate2, -plants4, -counts (green, on the step-5 head);
  -m3 (refused: role synced dirty); -gate3 (killed: the test commit changed the head), -plants5 (one plant
  survived; the test was added).

## Do not redo
- read_integer for strptime's fields (coordinator #11759: a different grammar).
