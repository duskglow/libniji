# STRTOD-PARSE-CORE: one fast float-parse core (design C)

Branch `task/strtod-parse-core`, base `origin/next` 2b0454594. Decision D-8.13 (reserved).

## What landed

- `num::parse::parse_float_bits` is the one core for strtof, strtod, strtold, the wide and `_l` forms, atof and
  scanf float fields (scanf still copies its field until design B). `parse_float` is a thin wrapper (unpacks).
- One-pass scan (first 19 significant digits, `truncated`), then Clinger's fast path (nearest; F64 and F32), then
  the Eisel-Lemire product generalized to all rounding modes and to F80 by an error interval (D-8.13), then the
  big-number path (`parse_decimal`, `#[cold]`, out of line) for the rest. Power-of-five table (q in -343..=308) and
  the 5^n inverses are computed at compile time with `assert!`s; no literal table.
- `parse_f64_short` (the separate strtod tier) is removed.

## Measured (plan harness `docs/plans/STDIO-ENGINE-DESIGN-ANALYSIS/run_counts.sh`, Haswell-EP build host, same host before/after)

See the report json `impact` and the hand-back for the final-head rows. Development probes (static libniji,
2,000,000 calls, instructions per call): strtod "2.5" 232, "3.14159265358979" 362, "1e300" 742.

## Things learned (do not redo)

- The first version regressed the short-tier rows (+51%): the big path's 12 KiB digit buffer inlined into the
  core's frame, stack-passed arguments, a modulo for the table index, `memcmpeq` for a one-byte radix and a
  per-digit significant-digit count. Fixed by `#[cold] #[inline(never)]` on the big path and `rare`, inlining the
  scanner into the callers, `get()` instead of `% len`, an inline first-unit radix test and position-bounded
  slice loops (`take_digits`).
- The agreement tests compare with the big path, which shares `radix_at` and the front end: absolute assertions
  for the radix and for exact dyadic values are in the forms test for that reason.

## State at hand-back (leg 2; code head 069691aa9, results/notes on top)

- Leg 2 fixed the two reds of leg 1's final jobs: the D-8.13 record's bare `|` (records check) and two SURVIVED plants
  (`exact-sticky-dropped`, `exact-range-past-55`). Both change only x87 results whose sub-precision bits vanish inside
  the product's low half (q <= 55) or inside the truncation of 5^56; the inputs were found by solving
  `w * 5^q mod 2^k` for a small residue (scratch script, exact integers against both mutants) and sit in the forms
  test as `EDGE`. No such F64/F32 input exists for q in 28..60 with w < 10^19 (same search).
- Jobs on shiki role sh1, all rc 0: `strtod-parse-core-gate3` (precheck + `affected --run` on 069691aa9: 19 suites,
  4951 passed, conformance 3/3), `strtod-parse-core-plants3` (13/13 CAUGHT), `strtod-parse-core-xcheck2` (10^7
  inputs per format x 4 modes, F32/F64/F80, agree with the big path, 84 s), `strtod-parse-core-counts-final`.
- Final harness rows (instr/call, libniji before -> after, stock): strtof_pi 3837.2 -> 272.4 (903.6); strtod_1e300
  6212.7 -> 743.3 (1400.2); strtod_pi 408.6 -> 362.5 (1159.0); strtod_short 226.4 -> 232.3 (691.3, +2.6%, within 5%);
  strtod_long_tail 577.1 -> 561.8 (494.7); sscanf_lf 3924.9 -> 3341.9 (2252.7); sscanf_lf_short 2084.5 -> 1695.7
  (1459.6). Kept gains: every printf/fprintf row ahead of stock within 1% of before (code untouched); strtol rows
  142-143 (were 166-169). bench/instr_limits.tsv has no strto/scanf rows; its printf rows are code this change
  does not touch.

## Exact next steps

None for this story: it is handed back. Follow-ups are design B (scanf input window: the field copy and `strz`).

## Open / next

- The `strtod_long_tail` row (4 KiB tail) is dominated by `strz` measuring the string; design B removes that.
- sscanf `%lf` is still ~1.5x: the rest is the scanf engine and its field copy (design B).
- F80 inputs outside q in [-343, 308] or with more than 19 digits take the big path (a larger table costs ~16 B
  per power; not measured as needed).
