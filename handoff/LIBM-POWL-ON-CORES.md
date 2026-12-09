# LIBM-POWL-ON-CORES (design (d) step M2): handoff

Branch `task/libm-powl-on-cores`, stacked on `task/libm-ld-heads-on-cores` (M1, not landed yet). Code head
`68c9a0dc8` (the handoff/report commit follows it). Decision D-10.138.

## What changed

* `crates/math/src/wide.rs`: `pow`'s general case on x87 is `pow_on_cores`: `z = y·ln|x|` (`pow_z`: L of the exact
  `|x|`, one product), `|z| < 2^-67` returns beside 1, `|z|` past `exp_limit` overflows/underflows, E on the 128-bit
  `z`, an E result at or above `2^16384` overflows, then one rounding test with the bound `pow_err(z)`. The old `mp`
  path is `pow_mp`: fallback (refused operands, subnormal results) and `_Float128`'s route. `y = 1, −1, 1/2` are read
  from `y`'s odd part (no 384-bit value on the hot path).
* `crates/math/src/wide_core.rs` (the M1 interface, extended, no second interface): `exp` takes any 128-bit argument
  (`exp_wide`, out of line so `coshl`'s exact path stays inlined: `e^h·(1 + l + l²/2)`, `2^-110.3`); `ln` is L of an
  exact operand (`wide_int_el::ln_fix`, `2^-103.2`); `round_within` is the rounding test with a caller's bound.
* `crates/math/src/wide_int.rs`: `round_within` (the D-10.56 test, bound as an argument); `round` = `round_within(ERR)`.
* The bound (D-10.138): for `|z| < 2^k`, `2^(k − 103.18) + 2^-110.3` relative, tested as `2^(k + 25) + 2^18 + 4`
  units of the last place. A fixed `2^-92` would hold only below `|z| = 2^11`.

## Evidence (shiki)

* 4-mode check: `wide_core::tests::pow_on_cores_agrees_with_the_wide_route_long` (10^6 pairs, 4·10^6 calls: general
  `x` in 2^±20 with `|y| < 64`, results near overflow/underflow, `x` near 1 with `|z|` log-uniform in `[2^-70,
  11300]`, negative `x` with integral `y`): 0 mismatches, 0 refused by the test, 742,676 calls with results outside
  the normal range (overflow settled on the cores; subnormal results to `mp`), worst error 0.47 of the stated bound.
  Job `libm-powl-on-cores-unit-4` (head before the `coshl` fix; the fix moves code only).
* Counts (`cbench_libm`, instructions per call): powl 100,751.2 → 1,441.8 (glibc 665.7); 0 of 179 rows above +0.5%.
  Before: `libm-powl-on-cores-counts-before` (M1 head `1e8829adf`); after: `libm-powl-on-cores-counts-after-3`.
* Timing (kotori, Ivy Bridge, `libm-powl-on-cores-timing-2`, staged at `6242ef647`): powl 296.4 ns vs glibc 381.5.
* Gate `libm-powl-on-cores-gate-2` green; plants 13/13 caught (`libm-powl-on-cores-plants-2`).

## Open / next

* Still 2.2x glibc in instructions: L and E are the integer tiers (~600 each). M3 (the shared double-double core)
  replaces `wide_core`'s bodies; `pow_err` must then be re-derived from M3's L bound (the head does not change).
* Subnormal `powl` results (`z` in about `[-11400, -11355]`) still take `mp` (~100k instructions): a subnormal-aware
  rounding of the E result would settle them. Proposed story, unmeasured.
* `_Float128` `powf128` still goes to `mp` directly: proposed story onto the three-limb tier as M1's handoff says
  for the hyperbolics.
