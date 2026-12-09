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

## State at refresh (leg 1 end, head ec6d57afb + this note)

- Jobs running on shiki role sh1 for head ec6d57afb: `strtod-parse-core-gate2` (precheck then `affected --run`),
  `strtod-parse-core-plants2` (13 plants, `/mnt/zram/claude/STRTOD-PARSE-CORE/plants-2`).
- SUPERSEDED: `strtod-parse-core-gate` (precheck red: clippy indexing, train-owned s08 view, long-sweeps row; all
  fixed in ec6d57afb), `strtod-parse-core-plants` (refused: stale `clinger-f64-bound` pattern, fixed),
  `strtod-parse-core-xcheck` (passed on ac5672509: 10^7 inputs per format x 4 modes, F32/F64/F80, 80 s; rerun on the
  final head), counts-after1..3 and measure4/5 (development).
- Before counts (base 2b0454594, harness, label `strtod-parse-core-counts-before`, log on shiki): strtod_pi 408.6,
  strtod_short 226.4, strtod_1e300 6212.7, strtod_long_tail 577.1, strtof_pi 3837.2, sscanf_lf 3924.9,
  sscanf_lf_short 2084.5 (ref 1159.7 / 691.8 / 1400.9 / 494.9 / 904.2 / 2254.0 / 1460.5).

## Exact next steps

1. `ssh shiki '~/bin/jobwait strtod-parse-core-gate2 strtod-parse-core-plants2'`; fix any red (plants: a SURVIVED
   plant needs a test, or `equivalent:` with the reason).
2. Cross-check on the final head: `ssh shiki 'setsid nohup ~/bin/jobrun strtod-parse-core-xcheck2 test -- sh -c ". ~/.cargo/env; cd ~/w/sh1 && NIJI_FLOAT_XCHECK=10000000 cargo test -p niji --lib num::parse::tests::core_agrees_with_big_path_on_random_inputs -- --exact --nocapture" </dev/null >/dev/null 2>&1 &'`.
3. Final counts after the gate (it uses the role tree): `ssh shiki '~/bin/jobrun --script ~/work/STRTOD-PARSE-CORE/counts.sh strtod-parse-core-counts-final counts final' < counts.sh`
   (the script is already installed at `~/work/STRTOD-PARSE-CORE/counts.sh`; harness copies in `~/work/STRTOD-PARSE-CORE/h/`);
   rows: `grep -E "^(strto|sscanf|printf|fprintf)" ~/logs/strtod-parse-core-counts-final.log`. Kept-gains check:
   strtod_pi <= 429, strtod_short <= 237.7 (5% over before) and both below the reference; strtol rows unchanged.
   Dev probe on this head's code: "2.5" 232, pi 362, "1e300" 742 instr/call.
4. Report json `handoff/reports/STRTOD-PARSE-CORE.json`, `ops handback-check`, hand-back with
   `JOBS: shiki:strtod-parse-core-gate2, shiki:strtod-parse-core-plants2, shiki:strtod-parse-core-xcheck2, shiki:strtod-parse-core-counts-final`.
   INFORMATIONAL: strtod_long_tail stays above the reference (strz measures the 4 KiB string: design B), and
   sscanf %lf is ~1.5x (scanf engine and field copy: design B).

## Open / next

- The `strtod_long_tail` row (4 KiB tail) is dominated by `strz` measuring the string; design B removes that.
- sscanf `%lf` is still ~1.5x: the rest is the scanf engine and its field copy (design B).
- F80 inputs outside q in [-343, 308] or with more than 19 digits take the big path (a larger table costs ~16 B
  per power; not measured as needed).
