# LIBM-LD-HEADS-ON-CORES (design (d) step M1): handoff

Branch `task/libm-ld-heads-on-cores`; code head `391ca7c43` (the handoff/report commit follows it). Decision D-10.137.

## What landed

* `crates/math/src/wide_core.rs`: the long double core interface the heads call (value `±m·2^e`, 128-bit `m`):
  E (`exp`, `expm1`, D-10.73's integer tier), L (`ln1p` on a 128-bit operand, new `wide_int_el::ln1p_wide`), the
  value arithmetic (`mul`, `add`, `div`, `sqrt`; quotient and root are `wide_int::arc`'s proved steps, now
  `pub(crate)`), and the one rounding test (`wide_int::round`, `2^-92`). `serves::<F>()` limits it to the x87 format.
* `crates/math/src/wide.rs`: `sinh`, `cosh`, `tanh`, `asinh`, `acosh`, `atanh` filter specials as before, compose the
  cores (`*_core`, each with its bound as a sum of core bounds in the comment), round once, and fall back to the
  old `mp` formula only when the test refuses. No term cancels, so no separate near-0 form is needed.
* `asinhl`/`acoshl` (and their `_Float128`/`f64x` rows, unchanged in behaviour) pass the boundary's `sqrtsd` seed via
  `wide::asinh_sqrt`/`acosh_sqrt` (s10_math.tsv rows, `cargo xtask math-gen`).

## Evidence (keke, Zen 1 build host)

* 4-mode CR: `wide_core::tests` (2000 operands per function; long sweep 10^6 per function, half in each hard
  region, registered in `cargo xtask long-sweeps`): 0 mismatches in 24·10^6 calls; fallback rate 0 for sinh, cosh,
  tanh, asinh, atanh, 3·10^-6 for acosh; worst errors 2^-103.1, -104.4, -102.7, -103.0, -104.2, -102.6 (stated bounds
  2^-100.2, -101.7, -100.2, -99.3, -99.6, -100.5). Jobs `libm-ld-heads-on-cores-unit-3`.
* Plants: 13/13 caught (`libm-ld-heads-on-cores-plants`, `handoff/LIBM-LD-HEADS-ON-CORES-plants.txt`).
* Counts, instructions per call (`cargo xtask bench --compare --counters cbench_libm`, before = origin/next
  `2b0454594` job `libm-ld-heads-on-cores-counts-before-2`, after = job `libm-ld-heads-on-cores-counts-after`):
  sinhl 42532 → 879 (glibc 126.7), coshl 42505 → 801 (112.5), tanhl 49376 → 843 (116.0), asinhl 86588 → 841 (74.0),
  acoshl 82256 → 1054 (86.1), atanhl 76148 → 965 (102.2). All 179 cbench_libm rows: none above +0.5%.
  Wall time on the build host (not a timing host): sinhl 12514 → 289 ns (glibc 79).

## Not done / open

* Cycle timing on a booked timing host: the booking (kotori, #186) became active but `ssh kotori` failed host-key
  verification from this host and from keke, so it was cancelled unused. Needs a working timing-host route.
* Still 4-12x glibc in instructions: the integer E/L tier (~300-400 per call) plus a quotient. M3 (the shared
  double-double core, ~209 for sinhl in the design prototype) is the next step; it replaces `wide_core`'s bodies only.
* Proposed story: `_Float128` hyperbolics onto the three-limb tier (`wide_int::quad::explog`) the same way.
* Cheap follow-up candidates (unmeasured): `cosh` uses one division for `1/e`; `sinh` one for `u/(1+u)`. A table
  value of `e^-r` from the same reduction would remove the quotient.

## Next step

LIBM-POWL-ON-CORES (M2, stacked on this branch) composes `powl` from `wide_core` the same way.
