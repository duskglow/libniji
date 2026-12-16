# LIBM-DESIGN-ANALYSIS: is there an underlying libm design we missed?

Research story, 2026-12-09. Findings and candidate designs only: no product code changes. Base: `origin/next`
70c0bf170. `file:line` references are at that commit. Every count is `instructions:u` per call on the Zen 1 build host (AMD EPYC
7551, AVX2 and FMA, stock = Ubuntu GLIBC 2.39-0ubuntu8.9) unless a line says otherwise. Sources are papers,
specifications, this repository and black-box runs of stock. No libc or libm source was read (CLEAN-ROOM-PAPERS,
owner 11-07 and 12-09; coordinator note on #9443).

## 0. Answer first

**The owner's premise holds for long double, for the compositions and for the code base's shape. It mostly
does not hold for float and double speed.**

1. **float and double already run a "fast kernel, test, fall back" design** (D-10.51 two-phase double, D-10.63
   one-pass float). Their remaining gap to stock is local, about 1.1-1.9x in round-to-nearest. The real exception
   is **directed rounding**, where the hot path is left: `pow_upward` 5.9x, `log_upward` 4.5x, `sin_upward` 3.9x.
2. **Long double is the foundational error, and it is structural.** The cores exist: `expl`, `logl`, `expm1l`,
   `log1pl`, `sinl` and `atanl` have quick tiers. But the functions built from them never call those tiers.
   `sinhl`, `coshl`, `tanhl`, `asinhl`, `acoshl`, `atanhl`, `powl` and `cbrtl` call the 384-bit `mp` directly
   (`crates/math/src/wide.rs:776-866`, against `exp` at `wide.rs:163-176`). That is the whole 100-1170x band.
   The hydra has bodies, but its heads are not attached to them.
3. **There is no core layer.** Exp-style kernels live in about ten files, the ln 2 split is defined in 9, and π
   reduction constants in 17 (section 2.3). Every speed story added a format-specific tier in front of a founding
   path; none moved a composition onto a shared core.
4. **Measured candidate (d): one core layer per precision, with a rounding test valid in every mode.** The
   prototypes run **round-upward at exactly the round-to-nearest cost**. The long double functions run on the
   same double-double core that double uses: `sinhl` drops from 42,278 instructions today to 209 (stock 124)
   and `expl` from 582 to 176 (stock 80), counted in one harness (section 4.1). Zero wrong results in 68 million checked calls across four modes,
   plus the exhaustive float sweeps of section 4.3.
5. **The owner's hypothesis (a), a fast kernel with exceptions on top,** is exactly right for float. The bare kernel
   beats stock and an exhaustive sweep lists its exceptions (0-4 per mode, section 4.3). For double and long
   double it cannot stand alone: there is no exhaustive list, so it needs a runtime test, and then it becomes (d).

**Recommendation:** adopt (d) as the libm architecture. It is (a) for float, (b)'s two-phase structure with
mode-agnostic testing for double, and the shared double-double core for long double. Migrate one composition
family at a time, long double first (largest measured gain, smallest blast radius). Each step deletes an `mp`
call from a common path instead of adding a tier (section 6). The decisions the owner needs are in section 7.

## 1. The contract, separated from any implementation

What libm must deliver, from the specification and the decisions on record. The implementation is free inside this.

| item | float | double | long double (x87) | _Float128 | source |
|---|---|---|---|---|---|
| accuracy | correctly rounded (CR) | CR | CR | CR | D-10.3, D-10.13, D-10.15, D-10.19, D-10.20; spec §10.0 requires only stock's documented ulp bounds; owner #2760/#2761 (11-05): accuracy wins near parity, never "9000x but correct" |
| rounding modes | all four, caller's MXCSR | all four, MXCSR | all four, x87 control word; precision control not honoured (always 64 bits) | all four (MXCSR) | D-10.9, D-10.13 |
| flags | inexact exactly when the result is inexact; underflow after rounding (x86); overflow per IEEE 754 | same | same | same | D-10.14 |
| errno | `MATH_ERRNO \| MATH_ERREXCEPT`; ERANGE only for ±∞/±0 results; the flag-only functions of §10.0 | same | same | same | spec §10.0 (glibc-functional-spec.md:1683-1694); D-10.2 |
| FTZ / DAZ | the caller's, honoured, never subverted | same | x87 has none | MXCSR | owner 10-23 (PH14-OWNER-RULINGS.md:117), D-10.22 |
| exact cases | computed exactly, no inexact (`pow(3,4)`, `log2(2^k)`, `cbrt(27)`) | same | same | same | D-10.14, D-10.19 |
| specials | C Annex F; NaN payload and sign rules | same | same | same | spec §10.0, D-10.10 |
| large arguments | trig reduced exactly for every finite input | same | same | same | spec §10.3 (Payne-Hanek) |

**Where speed matters, by usage** (an Ubuntu 24.04 system with 1,876 packages; importing ELF files, from the libm review pack's usage table). Double has 4,673 import edges, float 864, long double 248, `_FloatN`/f128 32.

* **Performance-relevant:** double `pow` 341, `sqrt` 273, `log` 224, `exp` 207, `sin` 205, `cos` 194, `log10` 188,
  `atan2` 149, `fmod` 135, `tan` 133, `sincos` 121, `round` 119, ... down to about 50 importers; float `powf` 67,
  `sqrtf` 57, `logf` 49, `sinf`/`cosf`/`expf` 34-36. These must be at or near parity, **in every rounding mode
  that real code uses** (round-to-nearest overwhelmingly; directed modes appear in interval arithmetic).
* **Correctness-relevant, speed must not be absurd:** every long double function (at most 9 importers: `sqrtl`,
  `powl`, `logl`), Bessel, gamma/erf, complex and `_Float128`. The owner's #5537 bound applies: never "several
  orders of magnitude slower". Today 13 long double rows break it (asinhl 1171x ... hypotl 42x).
* **No speed data at all:** `fmod` (135 importers), `round` (119), `ldexp` (99), `floor`, `ceil`, `modf`, `frexp`,
  `fmin`/`fmax`, `fma`, `nextafter`, `lround`. None has a bench row (review pack NUMBERS.md 1a). These are exact
  operations, outside this design question, but the gap is noted in section 7.

## 2. The dependency graph: the hydra's body

### 2.1 Cores

| core | what it computes | reductions it owns |
|---|---|---|
| **R-exp** | k = round(x·N/ln 2), r = x − k·ln2/N in several parts | ln 2/N split (Cody-Waite) |
| **R-trig** | k = round(x·N/π), r = x − k·π/N; Payne-Hanek beyond a bound | π/N split, 2/π bit table |
| **E** | 2^(j/N)·e^r, unrounded, with a proven relative bound | uses R-exp |
| **L** | e·ln 2 − log c_j + log1p(r), r = m·c_j − 1 | table of c_j, −log c_j |
| **T** | sin and cos of j·π/N + r, both from one reduction | uses R-trig |
| **A** | atan(j/N) + atan of a reduced argument | table of atan(j/N) |
| **S** | sqrt, hypot (hardware `sqrtsd`/`fsqrt`, HwOps D-10.112) | none |

### 2.2 Heads (which entry composes which cores)

| function | cores | note |
|---|---|---|
| exp, exp2, exp10, expm1 | E | exp10 needs y·log2(10) in double-double |
| log, log2, log10, log1p | L | log1p: L on 1 + x with the rounding error of 1 + x carried |
| pow | L (double-double out) → E (double-double in) | the error of L is amplified by \|y·log x\| (measured below) |
| sinh, cosh, tanh | E (expm1 form near 0) | |
| asinh, acosh, atanh | L (log1p form near 0), S | |
| sin, cos, tan, sincos | T | tan = sin/cos on one reduction |
| asin, acos, atan, atan2 | A, S | |
| cbrt | S-like (Newton on an E/L-free seed) | |
| erf, erfc | E (e^(−x²) factor) plus series and continued fractions | |
| lgamma, tgamma | L, E, T (reflection sin πx) | |
| j0, j1, y0, y1, jn, yn | T (Hankel phase), S, E/L in the asymptotic forms | |
| cexp, csin, ccos, csinh, ccosh, ctan, ctanh | E + T on one reduction | |
| clog, cpow, casinh, cacosh, catanh, casin, cacos, catan | L, A, S (+E for cpow) | |
| cabs, csqrt | S | |

### 2.3 What exists today, per format (tier in front of the founding path)

| family | float | double | long double | _Float128 |
|---|---|---|---|---|
| E, L (exp, log families) | one-pass double kernels (`fast32`) | quick + `*_nearest` + accurate dd + mp | integer and dd tiers, then mp (`wide.rs:171,196,223,247,285,301,321,354`) | three-limb integer tier, then mp |
| T, A (trig, inverse trig) | one-pass/quick | quick (`trig::quick`, `invtrig`) | integer tier (`wide.rs:565-751`) | integer tier |
| **hyperbolic** (E/L heads) | quick | quick, built on the exp quick core (`fast64::quick::sinh_tiered`, `hot/hyperbolic.rs:25-42`) | **none: mp directly** (`wide.rs:776-866`) | none: mp |
| **pow** (L→E) | one-pass | quick (`fast64::quick_pow`) | **none: mp** (`wide.rs:366`) | none: mp |
| **cbrt, hypot** | quick | quick | **none** (`wide.rs:503`) | none |
| gamma, erf, Bessel | quick tiers (`fast32`) | quick tiers (`fast_special`, `fast_gamma`, `fast_bessel`) | **none: 384-bit `special.rs`** | none |
| complex | parts from real quick kernels (`complex_fast*.rs`) | same | **none: 384-bit `complex_body.rs`** | mp with a Ziv ladder up to 3072 bits |

Duplication, counted in `crates/math/src`: exp-style kernels in about ten non-test files (`fast64.rs`, `fast64/quick.rs`,
`fast64/exp_log.rs`, `fast64/hyperbolic.rs`, `exp_log.rs`, `fast32/exp_log.rs`, `wide_dd.rs`, `wide_int_el.rs`,
`wide_int/quad/explog.rs`, `mp.rs`, plus `complex_body.rs`). Nine files define their own ln 2 split
(`grep -rlE 'const [A-Z0-9_]*LN2[A-Z0-9_]*\s*:'`) and 17 their own π constants. A double `log` call can pass three
separately proven implementations (D-10.60, `log_nearest`, the accurate path) before `mp`.

**Reading.** The rows the owner calls the hydra's heads, the 100-1170x long double rows, are exactly the cells
marked **none** whose cores **do** have a tier in the same format. The gap is the missing wiring between core and
composition, not a missing algorithm.

## 3. Candidate designs

The same evidence judges all four: the contract of section 1, the counts of section 4, and the cost of proof.

### (a) Fast kernel, special cases and hard cases handled on top (owner's hypothesis)

One fast kernel per function, with no runtime rounding test. Special operands are filtered before it, and the
inputs where the kernel rounds wrongly are listed as exceptions.

* **float:** works. A kernel evaluated in double has error about 2^-50. An exhaustive 2^32 sweep per rounding mode
  lists the inputs it gets wrong: expf 2 in RN and 0 in RU, logf 4 and 0, sinf 0 and 0 (section 4.3). The bare kernel is the cheapest measured variant (section 4.1).
* **double and long double:** cannot stand alone. The inputs cannot be enumerated, and the published worst-case
  tables (Lefèvre and Muller, "Worst cases for correct rounding of the elementary functions in double precision",
  ARITH-15, 2001; Lefèvre's later tables) cover only some functions and ranges. A double kernel with no test is
  therefore not provably CR. Adding a runtime test turns (a) into (d).
* **Shared primitives:** the same cores as (d). **Hardware dispatch:** as (d).
* **Error analysis:** a bound per kernel, plus the exception list as the proof (float). **Verification:**
  exhaustive float per mode; there is no complete verification for double.

### (b) Fast path with a rare correctly rounding slow path (two-phase; the structure of published work)

Quick phase with a proven bound and a rounding test, then one accurate phase (about 2^-120), proven CR against
published worst cases. (Daramy-Loirat et al., CRlibm report 2006; de Dinechin, Lauter, Muller, RAIRO-ITA 41(1)
2007; Sibidanov, Zimmermann, Glondu, "The CORE-MATH project", ARITH 2022: the paper only, not the code.)

* This is today's double structure **minus** the middle `*_nearest` tier and with `mp` replaced by a proven
  accurate phase. The quick phases are the same as (d)'s. The difference is the last tier: (b) needs one proven
  accurate kernel per function (expensive to write and prove: triple-double, Lauter 2005); (d) keeps `mp`
  as the last resort.
* Hard-case proof needs worst-case tables per function. Where none is published, `mp` with Ziv's strategy
  (Ziv, TOMS 17(3) 1991) is the only CR method; it terminates for these functions in practice.

**Relation to the 11-07 RETHINK.** `handoff/libm-rethink/DESIGN.md` section 4 prototyped the double `exp` quick
phase (77.0 instructions with FMA, round to nearest only, MXCSR-gated) and it landed as D-10.51/D-10.54. (d) keeps
that quick phase and adds three things RETHINK did not have: the directed-mode test without a mode read, the
mode-independent reduction, and one core shared across formats and across compositions.

### (c) Table-driven reduction with FMA polynomials (Gal, Tang)

Tang (TOMS 15(2) 1989; 16(4) 1990) and Gal and Bachelis (TOMS 17(1) 1991, accurate tables) are **techniques inside
a kernel, not an architecture**. Every prototype below already uses Tang's reduction. Gal's accurate tables would
remove the `T_lo` term (about 2 instructions) at the cost of a table search at generation time. Larger tables shrink
|r| and the polynomial but cost L1 space; the rethink measured that trade and set a 2-4 KiB cap
(`handoff/libm-rethink/DESIGN.md:96-99`, P4). On its own, (c) does not address the structural finding (section 2.3).

### (d) One core layer per precision, compositions on top, a rounding test valid in every mode (proposed)

1. **Cores** (E, L, T, A, S of section 2.1) return **unrounded** results with a proven relative bound: double output
   for float, double-double output for double and long double, three 64-bit limbs for `_Float128` (keep D-10.85's
   integer tier). Each core is proven once. A composition's bound is a sum of core bounds (pow: ε_L·|y log x| +
   ε_E, measured below).
2. **Heads** filter specials and exact cases (D-10.14 requires that before any in-place arithmetic), compose
   cores, and end in **one** rounding test.
3. **The rounding test works in the caller's mode without reading it.** The kernel runs in the caller's MXCSR
   or x87 mode, with its bound taken for directed rounding (error-free transforms are robust there: Boldo,
   Graillat, Muller, TOMS 44(1) 2017). The head returns R(zh + (zl + b)) when it equals R(zh + (zl − b)), where R
   is the hardware's current rounding. Rounding is monotone in every IEEE mode, so agreement of the two ends
   decides the correctly rounded result in **that** mode. No MXCSR read, no mode switch, and directed modes stay
   on the fast path. x87: one `fadd` of two doubles rounds to 64 bits under the control word, so the same test
   decides long double.
4. **Reductions are mode-independent:** k = roundsd(t, imm 8), the SSE4.1 rounding instruction with an immediate
   rounding control (Intel SDM vol. 2, ROUNDSD), where it is present. The common "add 1.5·2^52" shift rounds in the
   caller's mode. In directed modes it then lets |r| double: the polynomial bound breaks, and for sin/cos the two
   terms S·cos r and C·sin r can cancel without limit. The prototypes hit exactly this (section 4.4).
5. **Per type.** float goes through double kernels, either with the test (measured at 9-10 instructions) or as (a) with
   exception lists. double uses double-double-output cores with FMA. **long double uses the same double-double cores** at a
   higher degree (about 2^-90), with SSE/FMA arithmetic and x87 only for the final add. `_Float128` keeps the
   integer limbs. The last tier stays one per format: `mp` (384 bits) behind every core, reached at a measured
   rate.
6. **One hardware-dispatch mechanism:** keep D-10.50's load-time byte. Make the FMA and SSE4.1 variant of each core
   the HwOps path (D-10.112 already names "safe Rust code and the hardware instructions"), instead of the
   duplicated `kernels!` macro builds (`fast64.rs:64`). The SSE2 baseline keeps the shift trick and adds a
   round-to-nearest check (one `stmxcsr`), sending directed modes to the fallback as today.

## 4. Measurements (prototypes out of tree; sources in `handoff/libm-design-analysis/proto/`)

**What was built.** C prototypes of candidate (d)'s quick phase, written for this analysis from the papers above.
Every polynomial is a truncated Taylor series with exact coefficients, and every table is computed at start-up from
a binary128 reference written from textbook series (`q.h`): no recalled constants and no library source. Double
`exp`, `log`, `sin`, `pow`; float `expf`, `logf`, `sinf`, `powf`, each as `_t` (mode-agnostic test) and `_n`
(bare kernel, design (a)); long double `expl` and `sinhl` on **one shared double-double exp core**. Fallback =
the loaded libm's function, called at the measured rate. Build: gcc 13.3 `-O2 -mfma -mavx2` (the FMA variant;
the SSE2 variant was not built).

**Harness** (`count.c`): 256 operands per row from a fixed xorshift sequence, in the ranges of
`bench/c/cbench_libm.c`. Every row calls through one function pointer, so all rows pay the same call cost.
Median of 5 counted passes, instructions per loop iteration including the loop. Stock in this harness is 2
instructions below the pack's cbench rows on every function (exp 65.0 vs 67.1, log 61.0 vs 63.1, sin 98.3 vs
100.3, pow 139.0 vs 141.3, expf 37.0 vs 39.1).

### 4.1 Instruction counts (Zen 1 build host, job `libm-design-analysis-counts-2`; libniji today from job `libm-design-analysis-niji`)

Instructions per loop iteration (loop and call included; the empty loop with an identity call is 9.0). Same harness,
same operands for all three columns. RN = round to nearest, RU = round upward. The two counted runs of the job
gave identical medians. `_t` = with the mode-agnostic test, `_n` = bare kernel (design (a)).

| function | stock RN | libniji today RN | **(d) prototype RN** | stock RU | libniji today RU | **(d) prototype RU** | (d) vs stock RN | (d) vs today RN / RU |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| exp | 65.0 | 86.0 | **73.0** | 65.0 | 106.0 | **73.0** | 1.12 | 0.85 / 0.69 |
| log | 61.0 | 90.0 | **70.0** | 61.0 | 301.7 | **70.0** | 1.15 | 0.78 / 0.23 |
| sin | 98.3 | 124.9 | **82.8** | 108.1 | 422.3 | **82.5** | 0.84 | 0.66 / 0.20 |
| pow | 139.0 | 171.0 | **149.0** | 139.0 | 853.0 | **149.5** | 1.07 | 0.87 / 0.18 |
| expf | 37.0 | 55.0 | _t **45.0**, _n **36.0** | 37.0 | 55.0 | _t 45.0, _n 36.0 | 1.22 / 0.97 | 0.82 / 0.82 |
| logf | 41.0 | 58.0 | _t **51.0**, _n **42.0** | 41.0 | 58.0 | _t 51.0, _n 42.0 | 1.24 / 1.02 | 0.88 / 0.88 |
| sinf | 39.6 | 93.0 | _t **48.0**, _n **38.0** | 39.8 | 160.6 | _t 48.0, _n 38.0 | 1.21 / 0.96 | 0.52 / 0.30 |
| powf | 74.0 | 142.3 | _t **81.0** | 74.0 | 142.3 | _t 81.0 | 1.09 | 0.57 / 0.57 |
| expl | 80.0 | 582.0 | **176.0** | 80.0 | 637.0 | **176.0** | 2.20 | 0.30 / 0.28 |
| sinhl | 123.8 | 42,278.5 | **208.9** | 123.9 | 42,657.0 | **209.2** | 1.69 | **0.0049** / 0.0049 |

Fallback rates in this run: sin 0.78% (RN) / 0.39% (RU), pow 0.39% (RU), every other row 0. The fallback calls
are inside the counts.

**What the prototypes leave out** (so a product head costs a little more): the check that every exception is
masked (decision 3, about 3 instructions); exact-case filters (`pow` with integral y, about 2-4 on that path, D-10.14);
errno and the special-value paths (cold, outside the hot domain); and the SSE2 build. Read the (d) column as
roughly +3 to +6 for a product entry.

**Readings.**
* Directed modes: every (d) row costs the same in RU as in RN. Today RU costs 1.2-5x more than RN (pow 853 vs 171,
  sin 422 vs 125, log 302 vs 90).
* Long double through the shared double-double core: `sinhl` 42,278 → 209 (202x fewer; 1.69x stock) and `expl`
  582 → 176 (3.3x fewer than today's integer tier; 2.2x stock). Both use **the same** `exp_core_dd`, so
  `coshl`/`tanhl` are a few lines each on top of it.
* Round-to-nearest float/double: (d) is 0.84-1.15x stock and 13-34% below today's code. That is not parity for
  exp, log and pow, and the remaining 7-15% is kernel cost (polynomial degree, the 2-4 instructions of the test),
  not structure.
* float, (a) against the test: the bare kernel is 36-42 instructions (0.96-1.02x stock). The test costs 9-10
  instructions on every call (expf 45 vs 36, logf 51 vs 42, sinf 48 vs 38).

### 4.2 Accuracy of the prototypes' fast-path results

Job `libm-design-analysis-counts` (`./check 1000000`). The reference is binary128 from `q.h`; a result counts as
wrong when the fast path returned it and it differs from the correctly rounded reference in that mode. Each of 10
functions × 2 ranges (cbench's, and a wide range: exp ±600, log 2^±120 with 30% near 1, sin ±1000, pow x 2^±20
and y ±60) × 4 modes had 10^6 samples (long double 2.5·10^5). In total, **68,000,000 samples and 0 wrong
results.** Mode-averaged fallback rates on the bench range: exp 0.036%, log 0.017%, sin 0.63%, pow 0.27%, float
functions ≤ 0.003%, sinhl 0.002%, expl < 10^-6. On the wide ranges, fallbacks are almost all domain exits
(exp |x| ≥ 512: 14.7%; powf results past the hot range: 66%).

### 4.3 Exhaustive binary32 (all 2^32 inputs per mode; job `libm-design-analysis-exh`)

`exh expf|logf|sinf RN|RU`, 16 threads, 2^32 inputs per run. The reference is the stock x87 function rounded to
float; within 2^-58 of a float boundary, and on every disagreement, the binary128 reference decides (`q_decided`).
"_t wrong" counts the tested variant's returned results; "_n exceptions" counts the bare kernel's wrong results,
i.e. the list design (a) must carry. Fallbacks counted here are almost all domain exits (NaN/∞/out of the hot
range are most bit patterns).

| function | mode | _t wrong | _n exceptions (design (a) list) | decided by binary128 |
|---|---|---:|---:|---:|
| expf | RN | 0 | **2** | 2 |
| expf | RU | 0 | **0** | 11 |
| logf | RN | 0 | **4** | 4 |
| logf | RU | 0 | **0** | 0 |
| sinf | RN | 0 | **0** | 0 |
| sinf | RU | 0 | **0** | 0 |

RD and RZ were not swept (about 8 minutes of 4 cores each). They must be before (a) is claimed for a function.

### 4.4 What the prototypes taught (each was a defect caught by the 4-mode check before the counts were taken)

* **Reductions must not round in the caller's mode.** With the shift trick, directed modes produced 1-3 wrong `sin`
  results per 20,000 (|r| up to π/64 lets S·cos r and C·sin r cancel). With roundsd imm 8 the result was 0 in
  68·10^6.
* **Directed-mode bounds are about twice the round-to-nearest bounds**, and they matter. A `sin` bound of 2^-63 held in
  round-to-nearest but not in directed modes, because two roundings of terms near 2^-12·zh each cost a full ulp.
  Bound 2^-61 gives 0 wrong results; the fallback rate is 0.6%.
* **pow's bound must scale with |y·log x|.** A fixed 2^-62 failed near results of 2^949 (one wrong result in
  4,000 wide samples); ε = 2^-63 + |yh|·2^-66 gives 0 wrong results.
* **The test needs a normalised double-double** (|zl| ≤ ulp(zh)). Otherwise the inner sums of the test round at the
  size of the bound itself in directed modes.

### 4.5 Timing row for M3: the long double double-double core against the integer tier

The timing row the substrate ruling asked for before M3 lands: section 4.1's x87 `fadd` final rounding and double
division, timed and not only counted. Harness and scripts: `handoff/libm-ld-dd-core/` (`ldtime.c` on the
prototype sources of section 4). 256 operands per row in `bench/c/cbench_libm.c`'s ranges, called through one
function pointer. 15 passes interleave the rows; per row, the median over passes of `cycles:u` and `instructions:u`
(one perf group) and of `CLOCK_MONOTONIC` time. The tables give the lower of two rounds. Skylake-SP and Ivy Bridge
ran in booked quiet windows. No Zen 1 host can be booked, so Zen 1 ran unbooked on the build host (load about 1 of
80 threads). Builds: **FMA** (as section 4.1); **FMA + check** (ruling 3's "every exception masked" test, one
`stmxcsr`); **SSE2** (the baseline: Veltkamp/Dekker products in place of FMA, the shift trick for `k`, and the
round-to-nearest check, so directed modes fall back as item 6 of design (d) says). Fallback rate 0 on every
prototype row in round to nearest.

Cycles per call in round to nearest, loop and call included; instructions in brackets. "today" = libniji at the
merge base (integer tier behind today's envelope).

| row | CPU class | stock | today | dd FMA | dd FMA + check | dd SSE2 |
|---|---|---:|---:|---:|---:|---:|
| expl | Zen 1 | 102.5 [80] | 370.6 [596] | 199.0 [176] | 200.9 [181] | 290.5 [383] |
| expl | Skylake-SP | 183.8 [80] | 301.0 [596] | 186.6 [176] | 187.8 [181] | **331.4** [383] |
| expl | Ivy Bridge (no FMA) | 178.8 [80] | 329.9 [596] | - | - | 312.5 [383] |
| sinhl | Zen 1 | 150.8 [124] | 553.2 [876] | 253.3 [209] | 250.9 [213] | 356.5 [453] |
| sinhl | Skylake-SP | 224.6 [124] | 458.2 [876] | 242.7 [209] | 236.6 [213] | 403.0 [453] |
| sinhl | Ivy Bridge (no FMA) | 229.1 [124] | 510.4 [876] | - | - | 383.8 [453] |

Today's E/L family, cycles per call RN / RU (stock in round to nearest; stock's RU is within 6%), and the
counted instructions (Zen 1, cbench_libm `--compare --counters`):

| row | Skylake-SP today | Skylake-SP stock | Ivy Bridge today | Ivy Bridge stock | instr today / stock |
|---|---:|---:|---:|---:|---:|
| expl | 301.0 / 500.5 | 183.8 | 329.9 / 506.2 | 178.8 | 597.9 / 82.5 |
| exp2l | 352.4 / 375.0 | 122.1 | 408.9 / 427.2 | 129.8 | 758.0 / 63.4 |
| exp10l | 351.6 / 371.9 | 181.8 | 407.3 / 423.4 | 176.8 | 757.8 / 82.5 |
| expm1l | 354.6 / 384.5 | 175.6 | 400.3 / 430.0 | 173.6 | 762.8 / 70.6 |
| logl | 236.3 / 469.4 | 84.6 | 278.2 / 472.3 | 83.3 | 541.7 / 47.6 |
| log2l | 260.8 / 491.4 | 83.4 | 307.9 / 491.1 | 84.2 | 586.2 / 44.5 |
| log10l | 261.2 / 493.6 | 83.6 | 306.2 / 498.2 | 83.9 | 585.7 / 44.6 |
| log1pl | 354.6 / 569.8 | 87.4 | 391.4 / 577.6 | 89.2 | 833.5 / 46.6 |

Fallback to `mp` today: none on the bench ranges. The integer tier decides every random operand (about 3,200 per
function, `wide_int_el::tests::tier_agrees_with_the_wide_route`). Only the hard-case sets leave it (log1pl 232 of
740, expl 180 of 908), and they take the double-double tier before `mp`.

**Readings.**
* **FMA build: the double-double prototype wins on every timed row** (the bare prototype against today's full product, before the slim head; the proved product did not: item 9, D-10.139 amended), by 1.6-2.2x in cycles over today (expl 186.6 against
  301.0 on Skylake-SP, 199.0 against 370.6 on Zen 1). With ruling 3's check, expl on Skylake-SP is 1.02x stock
  in time (187.8 against 183.8), though 2.3x in instructions.
* **SSE2 baseline: the stage-1 rule stops M3 here.** Without FMA, the products double the instruction count (383
  against 176) and raise cycles 1.4-1.8x. expl is slower than today on Skylake-SP (331.4 against 301.0). On Ivy
  Bridge, the class that runs the baseline, it is 5% faster (312.5 against 329.9), and that is the bare prototype
  against today's whole product. Today's envelope is about 28% of expl's cycles: a Zen 1 `cycles:u` profile puts
  it in the MXCSR read and write, the wrapper and the x87 control-word read, an estimate from sampling. Taking that
  out, today's integer kernel (estimated near 240 cycles on Ivy Bridge) is about 1.3x faster than the SSE2
  double-double kernel.
* **The envelope is a separate, larger lever.** The all-masked check costs 1-2 cycles (5 instructions) beside the
  double-double chain. Today's envelope costs an estimated 105 of 370 cycles on Zen 1. In directed modes its mode
  switch doubles the logarithms' time for about 10% more instructions (logl RU 469.4 against RN 236.3 on
  Skylake-SP). A head that runs in place (design (d), item 3) gains this whichever kernel is under it.
* **Instructions mislead both ways here.** Today's integer tier runs at 1.6-2 instructions per cycle (596
  instructions, 301-371 cycles). Stock's x87 logarithms run near 0.5 (45 instructions, 83-103 cycles).

## 5. Recommended design

Candidate **(d)**, with **(a)** as its float special case. Why:

* It keeps the contract unchanged (CR in every mode, flags, errno, FTZ/DAZ honoured: in-place arithmetic
  on the caller's word, with hot domains that exclude subnormal inputs and outputs, so DAZ and FTZ cannot touch
  them). It uses no mode switch, and its proofs are per core plus a composition rule.
* It closes the largest measured gaps at their cause. Long double compositions move onto cores (section 4.1:
  sinhl 42,278 → 209, expl 582 → 176), and directed modes stay on the fast path (RU = RN cost in every prototype row).
* It retires code instead of adding tiers: per format, one core set and one `mp` fallback. The `*_nearest` tiers,
  the `elem_fast_dir`/`elem_switched` envelope variants and the long double integer tiers for E/L become candidates
  for removal as each family moves.

**Where it is not better** (stated as measured): the double prototypes in round-to-nearest are 0.84-1.15x stock and 13-34% below today in round-to-nearest (exp 73 vs 65, log 70 vs 61, pow 149 vs 139; sin 82.8 vs 98.3).
That is near today's code: in round-to-nearest the gap is in the kernels' own instruction counts, not in the
structure. Closing it is per-kernel tuning (degree, table size, the 2-4 instructions of the test), the null
result for that part of the premise.

## 6. Migration: each step retires a path, behind the existing tests

The existing CR suites (`special_cr.rs`, the `*_products.rs` sweeps, mathcmp) stay the gate. Every step is
bit-identical by construction (CR in, CR out), so the tests do not change. Gains are estimates from section 4,
labelled as such.

| step | what moves | retires | est. gain (instr) | work |
|---|---|---|---|---|
| M1 | long double `sinhl`, `coshl`, `tanhl` onto the existing `expm1l`/`expl` tier; `asinhl`, `acoshl`, `atanhl` onto `log1pl`/`logl` | 6 `mp` common paths (`wide.rs:776-866`) | 42-87k → ~1-2k with today's tiers (est.), ~209 with the dd core | S per family, uses today's tiers |
| M2 | `powl` = L(dd out) → E(dd in), with the bound of section 4.4 | `mp` pow path (`wide.rs:366`) | 100,795 → ~250 (est. from P_pow + P_expl) | M |
| M3 | one double-double E/L core for long double, shared with double | `wide_int_el.rs` integer E/L tier and `wide_dd.rs` | expl 582 → 176 (measured); timed in section 4.5: the prototype led in the FMA build, but the proved product behind the slim head was no faster than the integer kernel (item 9, D-10.139 amended), so the integer kernel stays in both builds | M; proof once |
| M4 | mode-agnostic test + roundsd reductions in the double quick phases (FMA build) | `elem_fast_dir`, `elem_switched` for those entries; directed-mode exits | pow_upward 829 → ~150, sin_upward 426 → ~83, log_upward 282 → ~70; **log done** (D-10.143: log_upward 282 → 110 instructions, 222 → 42 cycles, Skylake-SP unbooked; exp was already in place, D-10.94) | M; one proof per core |
| M5 | collapse double tiers to quick → `mp`, if the measured fallback × `mp` cost stays under 1 instr/call | `*_nearest` and accurate dd paths (D-10.60's three logs → one) | none per call; code and proof size | M per family, needs measurement first |
| M6 | long double `cbrtl`, `hypotl` on S + one Newton step in dd | `mp` paths | 36k/4.5k → ~100-200 (est.) | S |
| M7 | long double complex from real cores (as `complex_fast` does for float/double) | `complex_body.rs` common paths | clogl 73.6k, cexpl 118k → ~1k (est.) | M |
| M8 | long double specials (lgammal, erfl, Bessel) on dd cores | the 384-bit `special.rs` common paths | 10^5 → ~10^3 (est.) | L; per family |
| M9 | bench rows for `fmod`, `round`, `ldexp` and the other exact operations | a measurement gap | unknown until measured | S |

Order: M1 and M2 first. They are the 13 rows that break #5537, they touch only `wide.rs` heads, and they use cores
that already exist. Then M4, the widest reach (every double head, 4,673 import edges), then M3 and M5 as
consolidation.

## 7. Decisions the owner needs

1. **Adopt (d) as the libm architecture: core layer, heads that compose, one mode-agnostic test, one `mp`
   fallback per format.** Options: (d); (b) with proven accurate phases replacing `mp`; keep today's per-function
   tiers. **Recommend (d).**
2. **The long double substrate.** Options: double-double on SSE/FMA (measured here), the existing integer limbs
   (D-10.52), x87 arithmetic. **Recommend double-double** for E/L/T heads where it measures faster (expl:
   176 vs 582). Keep integer limbs for `_Float128`.
3. **Directed modes in place, no MXCSR read** (extends D-10.94 from `exp` to every head). This needs the unmasked
   trap case decided: kernel arithmetic would trap on intermediate inexact. Options: one `stmxcsr` test for
   "all exceptions masked" (about 3 instructions; the pack's `mxcsr_pair` row is 3.2), or none. **Recommend the
   one test**, cold path for unmasked traps.
4. **SSE4.1 `roundsd` in the FMA build only.** The SSE2 baseline keeps the shift trick and the round-to-nearest
   check. Every FMA CPU also has SSE4.1. **Recommend yes.**
5. **float: rounding test or exception tables** (design (a) proper). Measured: test 9-10 instructions per call;
   tables 0-4 entries per mode, mode-dependent. **Recommend choosing per function from a 4-mode exhaustive sweep: a bare kernel where the union of exceptions over the four modes is empty (sinf here: 38 instructions, 0.96x stock); otherwise the test, or a compare list when it is shorter than the test's 9-10 instructions (2 instructions per entry).**
6. **Hard cases for double:** keep `mp` (Ziv) as the last tier, or write proven accurate phases against
   published worst-case tables. **Recommend keeping `mp`** until a family's fallback rate × `mp` cost is shown to
   matter.
7. **Retire duplicate tiers as each family moves** (M5): accept removing working, proven code when the new
   path is measured no slower on every row (the ratchet). **Recommend yes**, one family per story.
8. **Close #1915** (FMA dispatch) as resolved by #2214 and D-10.25/D-10.50; it is still open on paper
   (review pack STRUCTURE.md section 4). **Recommend close.**

9. **M3 per build (section 4.5).** The double-double core wins on time in the FMA build and loses to today's
   integer kernel in the SSE2 baseline. Options: (a) the double-double core in the FMA build only, the integer
   E/L kernel kept for the baseline behind the same design-(d) head (one D-10.50 byte), retiring `wide_dd.rs`;
   (b) one core everywhere, accepting slower baseline rows (against the ratchet); (c) a cheaper non-FMA
   double-double (constants and table split ahead of time), timed on Ivy Bridge before choosing. **Recommend
   (a)**, with the in-place head (the envelope) as its own first step, since it pays on either kernel.
   **Ruled (a), with the in-place head first as its own step (ruling #12979; D-10.139).**
   **Product timed (ruling #13021; D-10.139 amended):** the proved double-double `expl` behind the slim head
   (420 instructions against the integer kernel's 511) took 78.4-78.5 ns against 77.9 ns on Skylake-SP
   (booked, five runs; `expl_upward` 87.7-88.3 against 88.5): no faster in time, so the integer kernel stays in
   both builds and the core did not land. Open design question for a next attempt: Skylake-SP decides by
   latency, not instruction count; the core's critical path (integer reduction, conversion to double,
   Horner and four double-double steps, the table product, conversion back, the integer rounding test) needs a
   shorter dependency chain than the integer kernel's, not fewer instructions.

## 8. Method, limits and reproduction

* Prototypes are not proofs. Their bounds are estimates checked by 6.8·10^7 random samples in four modes and by
  the exhaustive float sweeps; a product core needs the written error analysis that D-10.51 rows carry.
* Instruction counts, not time. x87 and division-heavy paths are where instructions mislead (developer flow §5);
  `expl`/`sinhl` use one x87 `fadd` pair at the end and one double division (sinhl), so a timing row is
  needed before M3 lands. Zen 1 only; the SSE2 build (Ivy Bridge class) was not counted.
* The pack's libniji numbers are from cbench at 70c0bf170; this document's libniji column is the same
  `libm.so.6` in this harness (job `libm-design-analysis-niji`).
* Reproduce: copy `handoff/libm-design-analysis/proto/` to a build host; `gcc -O2 -mfma -mavx2 -c protos.c`;
  `gcc -O2 -mfma -mavx2 -fno-builtin count.c protos.o idd.c -lm -ldl -o count`; `./count`;
  `gcc ... check.c protos.o -lm -o check; ./check 1000000`; `gcc ... exh.c protos.o -lm -lpthread -o exh;
  ./exh expf RN`.
