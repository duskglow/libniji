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

## Open / next

- The `strtod_long_tail` row (4 KiB tail) is dominated by `strz` measuring the string; design B removes that.
- sscanf `%lf` is still ~1.5x: the rest is the scanf engine and its field copy (design B).
- F80 inputs outside q in [-343, 308] or with more than 19 digits take the big path (a larger table costs ~16 B
  per power; not measured as needed).
