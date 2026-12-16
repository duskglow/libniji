# LIBM-F64-DIRECTED-INPLACE (libm design (d), step M4, double): handoff

Branch `task/libm-f64-directed-inplace`. Run 1 parks at the log family boundary (the brief allows that).

## Done in run 1
- Stage 1 (counts, Skylake-SP role host, unbooked at load ~170/48; job `libm-f64-directed-inplace-libm-f64-dir-counts-today`).
  Cycles per call RN / RU / RD / RZ: exp 31.2 / 39.4 / 42.1 / 39.6; log 33.1 / 222.5 / 206.3 / 207.9;
  sin 65.3 / 251.8 / 251.0 / 242.7; cos 60.2 / 248.9 / 248.8 / 240.6; pow 87.1 / 522.5 / 555.1 / 540.0.
  Instructions RN / RU: exp 85 / 105, log 89 / 282, sin 128 / 426, cos 120 / 423, pow 170 / 828 (glibc 63-141, flat).
- Ruling #13065: exp was already in place (D-10.94), so the 30% rule applies to log, sin, cos, pow only. exp's
  roundsd stage is optional: land only if RN is unchanged and RU faster in booked time.
- log (D-10.143): FMA build's `quick_log::fused::log_directed`, the same kernel run in the caller's direction plus
  a two-ended test with `RHO_DIR = 2^-63` (bound 2^-64.21, module doc "Directed rounding"); `x = 1` declines. Entry
  on `elem_fast_dir` (RN path byte-identical in behaviour; 89.1 instructions before and after). SSE2 baseline switches
  as before. After: log_upward/downward/towardzero 110 instructions, 41-44 cycles (from 282-291, 206-222).
- Bench rows added: cos_upward and RD/RZ rows for exp, log, sin, cos, pow (cbench_libm, budgets.tsv).

- Timing (Skylake-SP, whole host via ~/bin/timing, 3 interleaved rounds, ns base -> head): log_upward 59.6 -> 12.1,
  log_downward 59.8 -> 12.1, log_towardzero 60.6 -> 12.1; RN log 9.49 -> 9.49, exp 9.12 -> 9.10, pow 25.48 -> 25.51.
  Booking #208 still pending at hand-back (not cancelled, per the coordinator note).

## Decisions in force
- D-10.143 (this run), D-10.94 (exp), D-10.50 (SSE2 baseline keeps switching).
- Not retired: `elem_fast_dir`/`elem_switched`. The RN phase keeps its cheaper one-sided test (RULING NEEDED in
  the hand-back: the brief's single path puts the two-ended test on every RN call).

## What not to redo
- Do not move log's reduction to roundsd: it rounds nowhere (bit split, exact FMA).
- `bench --stage` takes no bench name; staged runs: `./xtask-bin bench --no-build --compare cbench_libm --rows ...`
  (no `--staged` flag there). Timing script: `~/work/LIBM-F64-DIRECTED-INPLACE/timing.sh` on the Skylake-SP host
  (base and head trees unpacked beside it).

## Next step
- sin/cos: the reduction uses the shift trick, which rounds in the caller's direction (analysis 4.4: 1-3 wrong
  results per 20,000 in directed modes): needs roundsd imm 8 in the FMA build and a directed bound (2^-61 in the
  prototype). Then pow (bound must scale with |y·log x|: analysis 4.4). Each: counts, booked timing, plants.
