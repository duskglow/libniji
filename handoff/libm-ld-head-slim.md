# LIBM-LD-HEAD-SLIM handoff

Branch `task/libm-ld-head-slim`, role mei:~/w/s1 (Skylake-SP). Decision D-10.140.

## What is in force
- `mathret::elem87` (crates/boundary/src/mathret.rs): one inline MXCSR read, one test (every exception masked),
  the x87 rounding direction (out-of-line `niji_machine_x87_cw_get`), the tier's `*_any_mxcsr` entry in the caller's
  MXCSR and x87 word, flags set through `fpu::settle` (hw = inexact). Unmasked trap or `None`: `mathret::elem`, unchanged.
- `niji_math::wide::{exp,log,sin}_any_mxcsr`: specials + the integer tiers only (`wide_int_el`, `wide_int::sin_cos`),
  no SSE arithmetic. Rows `exp l`, `log l`, `sin l` of s10_math.tsv use it; `q` rows unchanged.
- `fpu::is_all_masked` (crates/rt, outside the brief's Touches: the predicate belongs next to `is_default_control`).
- New bench rows `expl_upward`, `logl_upward`, `sinl_upward`, `powl_upward`, `atan2l_upward` (bench/, outside Touches;
  the brief's RU measurements need them).

## Baseline counts (merge base + bench rows, job libm-ld-head-slim-counts-base, Skylake-SP, per call)
| row | niji cycles | glibc cycles | niji instr | glibc instr |
|---|---|---|---|---|
| expl / _upward | 302.6 / 503.0 | 186.0 / 185.9 | 596.9 / 653.7 | 82.6 / 82.7 |
| logl / _upward | 241.5 / 470.6 | 85.6 / 84.6 | 540.8 / 597.4 | 47.3 / 47.3 |
| sinl / _upward | 278.7 / 493.5 | 540.4 / 540.6 | 623.8 / 680.4 | 1082.0 / 1081.7 |
| powl / _upward | 645.8 / 875.2 | 972.7 / 969.7 | 1439.8 / 1495.4 | 664.9 / 664.8 |
| atan2l / _upward | 415.9 / 445.4 | 175.9 / 177.6 | 736.2 / 792.4 | 44.6 / 44.6 |

## Not done / open
- powl and atan2l keep the switched envelope in directed modes (D-10.140 names why). Next: prove `wide_int::arc`'s
  f64 seeds for directed rounding (atan2l), and split pow's exact-power head from `Mp` (powl).
- No test delivers SIGFPE (no fork-based trap helper in s10_math_symbols.rs), so the "missing all-masked check" plant
  is not written: without a trap delivered, a head without the check is indistinguishable on the words the test uses.
  Next: an `in_child` helper (as appendix_a_primitives.rs has) asserting SIGFPE for expl under unmasked inexact.
- Inline `fnstcw` would save the call per x87 head; fpregs.rs permits only D-X.44's templates (ruling needed).
- Timing (Zen 1, Skylake-SP via `ops timing-book`) not run in this leg.
