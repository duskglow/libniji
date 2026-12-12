# STRPTIME-PARSE: strptime's parse, profiled first

Branch `task/strptime-parse` (from origin/next a9379f1d3). Role mei s1 (Skylake-SP).

## Profile before any change (step 1)
Per-call counts, release products, `validation/percall/strptime.c` (new spec; C locale, zeroed tm per call), job
strptime-parse-base on origin/next code:

| case | glibc | libniji | ratio |
|---|---|---|---|
| strptime_iso `%Y-%m-%d` | 480 | 1336 | 2.78 |
| strptime_datetime `%Y-%m-%d %H:%M:%S` | 754 | 1949 | 2.58 |
| strptime_clf `%d/%b/%Y:%H:%M:%S %z` | 7431 | 17969 | 2.42 |

One call traced (`wl_trace.sh --list`, call 11), each instruction charged to the libniji source line that issued it
(core library code inlined into a line counts against that line):

| phase (strptime_iso, 1304 traced) | instr | share |
|---|---|---|
| fields: `number` digit loop, its `skip_space`, `Input::at` | 330 | 25% |
| finish: copy of `Parsed` out and Option repacking (parse.rs:299) 84, body 71, civil maths 131 | 286 | 22% |
| entry: boundary (timefmt, strz windows, strnlen x2, strlen of the format, locale) | ~250 | 19% |
| `conversion` (validity, closures, dispatch, `set`) | 176 | 13.5% |
| `walk` (per format character: space test, `%`, flags, width, modifier) | 170 | 13% |
| set-up (`Time::of`, facts, `Scan`/`Acc` init) and the retry loop | 83 | 6% |

- datetime (1916): the same shape; fields 641, conversion 373, walk 315, finish 286 (fixed).
- clf (17795): the month name dominates: `%b` tries 48 candidates (4 month tables x 12) through `prefix`, each
  character decoded (`text.rs` 4158) and case-folded through `wtrans` (`locale/mod.rs` 3435, `ctype.rs` 1196).
  The parse proper is under 10% of that row.
- The digit loop is about 17 instructions a digit (bounds test, digit test, width test, the early-stop multiply,
  the accumulate); `is_space` is 8 per format character in `walk`.
