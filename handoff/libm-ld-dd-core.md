# LIBM-LD-DD-CORE(-3): handoff (dd core timed and not landed; exp2l/exp10l on the slim head)

Branch `task/libm-ld-dd-core-3` (role mei:~/w/s2), code head e406db4d9 on merge base 284aa4aa6 (origin/next).
Report: `handoff/reports/LIBM-LD-DD-CORE-3.json`. Earlier records: `handoff/reports/LIBM-LD-DD-CORE.json`,
`-2.json`, `docs/plans/LIBM-DESIGN-ANALYSIS.md` section 4.5 and item 9.

## Decisions in force
* **D-10.139, amended (ruling #13021):** the integer E/L kernel (`wide_int_el`) stays in both builds until a
  double-double core measures faster IN TIME. No FMA dispatch for the x87 exponentials.
* D-10.140: the slim head (`mathret::elem87`), unchanged.
* **D-10.142 (this run):** `exp2l`, `exp10l` run on the slim head with the integer kernel, like `expl`
  (`wide::exp2_any_mxcsr`, `wide::exp10_any_mxcsr`, one shared check `exp_family_any`; integers, tiny
  arguments and refused results go to the envelope).
* D-10.141 (dd core for expl) is withdrawn: the record left the tree with the core.

## The dd core is kept in the branch history, not in the tree (ruling #13021: no unrouted code lands)
Commit **35638d00f** (`Run exp2l and exp10l on the double-double core as well`) holds the whole core: `crates/math/
src/wide_dd_core.rs` (proof D0-D6, now also for `2^x`/`10^x` via E1), `wide::fma_build` (expl/exp2/exp10 entries),
`hot::exp_family_any!` FMA selection, `wide_int_el::exp_scale`/`exp_reduce`, the `WD_*` tables
(`ld_explog_tables.rs`), the tests (`core_bound_holds_on_the_reduction_edges`,
`exp_through_the_core_is_correctly_rounded_in_every_direction`, head test over both builds) and D-10.141.
Restore with `git checkout 35638d00f -- <paths>`.

## Measured (mei, Skylake-SP)
Timing 1 (booked 206, job mei:ldddc3-time, staged d96ee19d4, 5 runs; FMA build = dd core, SSE2 build = next's code):
| row | dd core ns (instr) | integer kernel ns (instr) | glibc ns |
|---|---|---|---|
| expl | 78.42, 78.50 (420) | 77.93 (511) | 55-58 |
| expl_upward | 88.31, 87.70 (419) | 88.51 (512) | 54-64 |
Verdict: dd slower on the RN row (ranges disjoint) -> not landed (D-10.139).

Timing 2 (booked 207, job mei:ldddc3-time2, staged code = e406db4d9, 5 runs, interleaved new/old/new, then both
without FMA; old = d96ee19d4, whose exp2l/exp10l/logl/sinl and SSE2-build expl are next's code):
| row | new ns (instr) | next ns (instr) | glibc ns (instr) |
|---|---|---|---|
| exp2l | 76.93, 76.92, 76.84 (508.7) | 103.65, 103.76 (758.4) | 35.8 (63.4) |
| exp10l | 77.03, 77.05, 77.01 (508.8) | 103.64, 103.66 (757.4) | 54.0 (82.5) |
| expl | 75.93, 75.98, 75.90 (494.8) | 77.94 (510.8) | 57.9 (82.6) |
| expl_upward | 86.06, 86.09, 86.06 (495.8) | 88.21 (511.8) | 64.0 (82.7) |
| logl | 58.73, 58.68, 58.65 (438.5) | 58.36, 58.66 (438.5) | 25.1 (47.3) |
| sinl | 68.67, 68.69, 68.70 (569.6) | 68.66, 68.49 (569.7) | 158.4 (1081.8) |
logl's code is unchanged; its spread equals the same binary's run-to-run spread (58.36 vs 58.66, old tree).
expl's -16 instructions come from the shared `exp_family_any` (same logic, different inlining).

## Design question the timing raised (for the next attempt)
Skylake-SP decides by latency, not instruction count: 420 dd instructions ran no faster than 511 integer ones.
The core's critical path (integer E1 reduction, u128 -> double, Horner, four dependent dd steps, table product,
double -> u128, integer rounding test) must be shorter than the integer kernel's; candidates: a larger table to
shorten the series, dd-native reduction (no u128 round trip), a rounding test on the dd value. Time it on
Skylake-SP before anything else.

## Jobs (final head e406db4d9; see report json)
mei:ldddc3-gate3, mei:ldddc3-plants3 (2 CAUGHT, 2 EQUIVALENT: the integer check is an early reject; the rounding test refuses exact results anyway), mei:ldddc3-counts2, mei:ldddc3-time2 and mei:ldddc3-time (timing).
Superseded: ldddc3-gate, ldddc3-plants (killed: role synced before the commit); ldddc3-gate2 (red: links failed on a niji-boundary rlib the killed build left referencing undefined anon symbols; `cargo clean -p niji-boundary` fixed it); ldddc3-plants2 (2 SURVIVED, reclassified EQUIVALENT); ldddc3-counts1 and ldddc3-t1
(dd-routed tree), ldddc3-stage (argument order).

## Open / next
* expm1l next (ruling #13013 order): it needs its own head check (`exp_special(x, true, true)`, the -1 limit,
  `near_x`) and the integer kernel's E4 path; same slim-head move, then a booked timing.
* Then the logs not yet on the head (log2l, log10l, log1pl), M1's hyperbolics.
* #13010: the head and envelope are about 97 instructions of an `expl` call (not chased here).
