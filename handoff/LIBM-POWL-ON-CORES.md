# LIBM-POWL-ON-CORES (design (d) step M2): handoff

Branch `task/libm-powl-on-cores-3` (continues `task/libm-powl-on-cores-2` and `task/libm-powl-on-cores`; M1 has
landed on next). Code head `68c9a0dc8`, unchanged in the -2 and -3 runs (handoff and report commits follow it).
Decision D-10.138.

## LIBM-POWL-ON-CORES-3: back to CI, no change

* Ruling #9778/#9780 accepted the LAYOUT-JITTER reading and held the branch for STARTUP-INSTR-LAYOUT, which has
  landed on next (`e2fdf1347`, `handoff/STARTUP-INSTR-LAYOUT.md`). Its answer: on keke (Zen 1) next and
  next + this branch link byte-identical static `cbench_startup` programs and `libc.a`; `startup_instr_c` is 2236
  in both (limit 2237). This branch changes `libm.so.6` only, so it cannot move that row. Nothing to change here.
* This run: clippy and `cargo xtask static` on the inherited head, both rc 0 (shiki); then the direct-tier gate and
  the same 13 plants (`handoff/LIBM-POWL-ON-CORES-3-plants.txt`, a copy of the -2 file) on the final head.
  Jobs: `libm-powl-on-cores-3-gate`, `libm-powl-on-cores-3-plants` (shiki).
* Not redone: counts, timing and the 4-mode check (the code is the same; numbers below).
* Exact next step: none for this story; it goes to CI. If `startup_instr_c` is red again on keke with this branch,
  compare the static bench program (or `libc.a`) with next's first, as STARTUP-INSTR-LAYOUT recommends: if they
  are byte-identical, the red is another story's.

## LIBM-POWL-ON-CORES-2: the CI red (startup_instr_c 2249 > 2237 on keke)

* Not this branch's cost, measured on shiki (Haswell), `cargo xtask startup-pair`, 5 rounds per side, exact (job
  `libm-powl-on-cores-2-startpair`): merge base `1e8829adf` 2265 vs head 2265 (+0); next `e0eb6cee9` 2265 vs
  next + branch (`git merge-tree` tree `3e2b925`, what the train built) 2265 (+0). The other start-up rows got
  cheaper: printf/setloc/wctype −121..−122 (base vs head), −495..−515 (next vs merged).
* The branch touches only `crates/math` (powl); nothing it changes runs at start-up. The merged static
  `cbench_startup` binary still lays out differently (`.text` −3264 B, `.rodata` one page lower and +16 B, `.bss`
  −48 B), and the limit row exists only for keke's EPYC 7551 with 2 instructions of headroom (2235 measured on
  12-01). The same row went red on keke for unrelated trains: STDIO-PERF-FOLLOWUPS-2 2241, STATIC-MALLOC-INTERNAL-2 +
  GATE-VARIANT-BUILD-OVERLAP 2259, SPEC-ABI-TABLES-REPRO-2 2249, the 14:32 train 2249; next alone passed.
  So the EPYC count moves with the layout (cause not pinned: no probe run on keke, not this run's role).
* Flag #9778 (ruling): treat as LAYOUT-JITTER; hold until the row's layout sensitivity is fixed or a keke
  measurement of next vs next + branch decides. Do not change powl or the limit to chase it.
* Exact next step: on the coordinator's answer, either re-queue as is, or (if a keke pair is wanted) run
  `cargo xtask startup-pair --base <next tree> --head <next + branch tree> --rows startup_instr_c` on an EPYC 7551.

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
