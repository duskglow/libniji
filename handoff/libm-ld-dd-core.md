# LIBM-LD-DD-CORE: handoff (stage 1 done; stopped by the brief's stage-1 rule; ruling #12979 taken)

Branch `task/libm-ld-dd-core`; content head 397f0d4b3 (report: `handoff/reports/LIBM-LD-DD-CORE.json`). No code
changed. Merge base 8226a6be1.

## Decisions in force
* **D-10.139 (ruling #12979):** the double-double E/L core serves the **FMA build only**. The SSE2 baseline keeps
  today's integer E/L kernel (`wide_int_el`) behind the same design-(d) head, chosen by D-10.50's load-time byte.
  Retire `wide_dd.rs`, and the integer tier's use in the FMA build only, family by family, when a family measures
  no slower on every row. `_Float128` keeps its integer limbs.
* **LIBM-LD-HEAD-SLIM comes first, as its own story:** the in-place x87 head and envelope (no MXCSR write; one
  all-masked `stmxcsr` check). The continuation of this story stacks on it.

## Stage-1 table (cycles/call, loop and call included; instructions in brackets)
Timed: Skylake-SP and Ivy Bridge booked (bookings 201, 202, both cancelled after use); Zen 1 unbooked on keke
(not timing-capable in ops; load about 1 of 80 threads). SSE2 RU prototype rows fall back by design (rate 1.0).

| row | class | mode | stock | today | dd FMA | dd FMA + check | dd SSE2 |
|---|---|---|---:|---:|---:|---:|---:|
| expl | Zen 1 | RN | 102.5 [80] | 370.6 [596] | 199.0 [176] | 200.9 [181] | 290.5 [383] |
| expl | Zen 1 | RU | 102.5 [80] | 418.1 [652] | 198.9 [176] | 200.9 [181] | 446.6 (falls back) |
| expl | Skylake-SP | RN | 183.8 [80] | 301.0 [596] | 186.6 [176] | 187.8 [181] | 331.4 [383] |
| expl | Skylake-SP | RU | 184.9 [80] | 500.5 [652] | 186.6 [176] | 187.7 [181] | falls back |
| expl | Ivy Bridge | RN | 178.8 [80] | 329.9 [596] | - (no FMA) | - | 312.5 [383] |
| expl | Ivy Bridge | RU | 179.9 [80] | 506.2 [652] | - | - | falls back |
| sinhl | Zen 1 | RN | 150.8 [124] | 553.2 [876] | 253.3 [209] | 250.9 [213] | 356.5 [453] |
| sinhl | Zen 1 | RU | 151.2 [124] | 606.0 [932] | 254.1 [210] | 252.8 [214] | 632.6 (falls back) |
| sinhl | Skylake-SP | RN | 224.6 [124] | 458.2 [876] | 242.7 [209] | 236.6 [213] | 403.0 [453] |
| sinhl | Skylake-SP | RU | 222.7 [124] | 482.7 [932] | 244.9 [210] | 238.2 [214] | falls back |
| sinhl | Ivy Bridge | RN | 229.1 [124] | 510.4 [876] | - | - | 383.8 [453] |
| sinhl | Ivy Bridge | RU | 227.5 [124] | 523.3 [932] | - | - | falls back |

The whole E/L family today against stock (Skylake-SP and Ivy Bridge, RN and RU) and the counts are in
`docs/plans/LIBM-DESIGN-ANALYSIS.md` section 4.5. Fallback to `mp` today is 0 on the bench ranges.

**Envelope profile** (Zen 1, `perf record -e cycles:u`, expl rows only, libniji at the merge base):
`niji_machine_mxcsr_get` 13.7%, the `expl` wrapper 8.9%, `niji_machine_mxcsr_set` 4.0%, `niji_machine_x87_cw_get`
1.0%. Together about 28%, roughly 105 of 370 cycles (an estimate from sampling). logl looks the same (15.5%, 11.6%,
4.0%, 0.5%). The all-masked check measured 1-2 cycles (+5 instructions) beside the double-double chain, so the
cost lies in the MXCSR write and restore and the mode switch. In RU that switch doubles the logarithms' time
(logl on Skylake-SP 469.4 vs 236.3).

## Jobs
`keke:libm-ld-dd-core-counts-2` (cbench_libm `--compare --counters`; it repeats `-counts-before` within 0.5 instructions), `keke:libm-ld-dd-core-rates-2`
(integer-tier decision rates), `mei:libm-ld-dd-core-timing1`, `kotori:libm-ld-dd-core-timing1`,
`mei:libm-ld-dd-core-timing2`, `keke:libm-ld-dd-core-gate`. Harness: `handoff/libm-ld-dd-core/` (`build.sh` makes
the FMA, FMA + check and SSE2 variants of `ldtime`; `trun.sh` runs stock and libniji, two rounds; `summ.py` turns
the logs into tables). The prototypes stay in `handoff/libm-design-analysis/proto/`.

## Open questions
* x87 precision control: one `fadd` under the caller's control word also follows its precision-control field
  (PC = 53 or 24 bits rounds to fewer bits). Probe the reference under PC = 53 before fixing the head (this
  belongs to LIBM-LD-HEAD-SLIM).
* The prototype's double-double reduction uses `roundsd` (SSE4.1), which every FMA CPU has. The FMA-only core
  therefore needs no shift trick and no round-to-nearest check.

## What not to redo
* Stage 1 for the FMA build: the dd path is faster on every timed row and class. Do not re-time it until the
  product core exists; time the product rows then, against the slim head on the integer kernel.

## Exact next step (continuation, stacked on LIBM-LD-HEAD-SLIM)
Start at the brief's stage 2, **FMA build only**.
1. Write the double-double E core (from `exp_core_dd` in `handoff/libm-design-analysis/proto/protos.c`: a
   three-part Cody-Waite `ln2/128`, a 128-entry table, a degree-8 Taylor series with three dd steps) and an L
   core, as the HwOps FMA variant (D-10.50/D-10.112). Prove the bound (about `2^-90`) in the D-10 record.
2. Put it under LIBM-LD-HEAD-SLIM's head for the FMA build only, family by family (exp, exp2, exp10, expm1, then
   the logs, then M1's hyperbolics). Keep the SSE2 path on `wide_int_el`.
3. Before and after counts on every moved row, plus timing on Skylake-SP (booked) and Zen 1. Retire `wide_dd.rs`
   for a family only when no row is slower.
