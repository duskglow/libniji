//! Round-to-nearest in-place fast tier for the `double` `expm1`, `log1p` and `cbrt`
//! (Ziv's strategy as in [`crate::fast64`]); the hyperbolic
//! family is in `fast64/hyperbolic.rs` and shares this file's error terms and rounding. Each
//! entry forms `f(x)` as a double-double `y` with a proved bound `eps` and rounds it by
//! [`crate::fast64::settle`]; `None` sends the caller to the accurate path unchanged (D-10.13),
//! so every answer is the correctly rounded one and no accuracy contract changes.
//!
//! Notation: `u = 2^-53`; "units of `2^m`" means a value is stored as `y` with the real value
//! `y·2^m`. The exp kernel ([`crate::fast64::exp_kernel`]) gives `y` with `|e^r·2^(j/64) − y| <=
//! 2^-49.8·th·|T| + th·2^-74 + 2^-101` (its proof), and `fast64::reduce_exp` is within `2^-106.5`;
//! with `th <= |y|/0.994` and the computed `|tail|` within `5u` of `|T|` that is at most
//! `|y.hi|·(2^-49·|tail| + 2^-73)` in units of `2^m` ([`exp_err`]).
//!
//! The arguments: every entry refuses NaN, infinities, `|x| < 2^-60` and the ends of its range
//! before any arithmetic, so every intermediate stays normal and far from overflow and only
//! inexact is raised in hardware (the reasoning of the `fast64` in-place entries). The results
//! are irrational for every accepted `x` (Lindemann–Weierstrass for the exponential forms, the
//! logarithm of a rational other than 1) except the exact cubes of `cbrt`, which are declined
//! after the test ([`cbrt_nearest`]; the refused attempt's inexact is undone by the caller,
//! `mathret::elem_fast_cold`). The FMA build ([`fused`]) is the same arithmetic with every exact
//! product one FMA (`dd::two_prod_fma`), so the same results bit for bit (see `fast64`'s
//! `kernels!`).

#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)] // exponents of bounded range

use crate::dd::{self, fast_two_sum, two_sum, Dd};

/// 2^-49: the series tails' relative error bound, doubled.
pub(super) const TAIL: f64 = f64::from_bits(0x3ce0_0000_0000_0000);
/// 2^-73: the exp kernel's error other than the tail's, relative to `|y.hi|` ([`exp_err`]).
const E73: f64 = f64::from_bits(0x3b60_0000_0000_0000);
/// 2^-70: covers the truncation of each short series and its other roundings (each below 2^-72).
pub(super) const R70: f64 = f64::from_bits(0x3b90_0000_0000_0000);
/// 2^-96: covers the double-double steps after a kernel (each below 2^-98 of the result).
pub(super) const R96: f64 = f64::from_bits(0x39f0_0000_0000_0000);
/// 2^-60, the least `|x|` handled (as the `fast64` entries).
pub(super) const TINY: f64 = crate::exp_log::TINY;
/// 2^-6: below it `expm1`, `sinh` and `tanh` use their series, at and above it the exp kernel.
pub(super) const SMALL: f64 = 0.015_625;
/// 2^-7: below it `log1p` uses its series.
const SMALL_LOG: f64 = 0.007_812_5;
/// `x < 2^960` for `log1p` keeps `w.lo/w.hi` normal (`|w.lo| >= 2^-52` when nonzero and `x >= 2`).
const LOG1P_MAX: f64 = f64::from_bits(0x7bf0_0000_0000_0000);
/// Two-sided rounding-test half-width for `cbrt_nearest` (`2^-64`, > 2.4x above the `2^-65.3` bound).
const RHO_CBRT: f64 = f64::from_bits(0x3bf0_0000_0000_0000);
/// `2^(-r/3)` for `r = 0, 1, 2`.
const CBRT_INV_S: [f64; 3] = [
    f64::from_bits(0x3ff0_0000_0000_0000),
    f64::from_bits(0x3fe9_65fe_a53d_6e3d),
    f64::from_bits(0x3fe4_28a2_f98d_728b),
];
/// `m_j^(-1/3)` for `m_j = 1 + (j + 0.5)/128`, `0 <= j < 128` (1 KiB): puts `|1 − z·g0³| < 2^-8`.
const fn cbrt_inv_table() -> [f64; 128] {
    let mut out = [0.0f64; 128];
    let mut j = 0;
    let mut m: f64 = 1.0 + 0.5 / 128.0;
    while j < 128 {
        let mut g = 1.0f64;
        let mut k = 0;
        while k < 8 {
            g = g * (4.0 - m * g * g * g) * (1.0 / 3.0);
            k += 1;
        }
        out[j] = g;
        j += 1;
        m += 1.0 / 128.0;
    }
    out
}
static CBRT_INV_M: [f64; 128] = cbrt_inv_table();

/// `a·b + c` (SSE2 build).
#[inline(always)]
fn ma(a: f64, b: f64, c: f64) -> f64 {
    a * b + c
}

/// `c − a·b` (SSE2 build).
#[inline(always)]
fn fnma(a: f64, b: f64, c: f64) -> f64 {
    c - a * b
}

/// [`exp_kernel`](crate::fast64::exp_kernel)'s error in units of `2^m` (module doc).
#[inline(always)]
pub(super) fn exp_err(y: Dd, tail: f64) -> f64 {
    dd::abs(y.hi) * (TAIL * dd::abs(tail) + E73)
}

/// The rounding: `y·2^m` correctly rounded to nearest, or `None` (the exact test).
#[inline(always)]
pub(super) fn round(y: Dd, eps: f64, m: i32) -> Option<f64> {
    crate::fast64::settle(y, eps, m, crate::status::Rounding::Nearest).map(|(v, _)| v)
}

/// The entries in one build; `$k` is the kernels' module, `$prod` the exact product.
macro_rules! entries {
    ($(#[$a:meta])*; $(#[$p:meta])*; $k:ident; $prod:path; $ma:path; $fnma:path) => {

/// `x + x²/2 + x³·(1/3! + … + x⁶/9!)` for `TINY <= |x| < 2^-6`, the error at most
/// `2^-49·|tail| + 2^-70·|y|`. Truncation: the omitted terms are below `|x|^10/10!·1.02 <
/// 2^-75·|x|`. The head `x + x²/2` is exact as a double-double (`$prod`, `two_sum`); the tail
/// `T` is evaluated with the coefficients' roundings, six Horner steps on terms that fall by
/// `2^-8` each and two products: below `6u·|T| < 2^-50·|T|`, and carried by two additions
/// (`2u·|T|` and `2^-105·|x|`). The last Fast2Sum is exact (`|lo| <= 2^-12·|a.hi|`).
$(#[$a])*
fn expm1_series(x: f64) -> (Dd, f64) {
    const C: [f64; 7] = [1.0 / 6.0, 1.0 / 24.0, 1.0 / 120.0, 1.0 / 720.0, 1.0 / 5040.0, 1.0 / 40320.0, 1.0 / 362_880.0];
    let q = C[0] + x * (C[1] + x * (C[2] + x * (C[3] + x * (C[4] + x * (C[5] + x * C[6])))));
    let s = $prod(x, x);
    let tail = x * s.hi * q;
    let a = two_sum(x, 0.5 * s.hi);
    let y = fast_two_sum(a.hi, a.lo + (0.5 * s.lo + tail));
    (y, TAIL * dd::abs(tail) + R70 * dd::abs(y.hi))
}

/// `e^x − 1` for the in-place entry: `2^-60 <= |x|`, `−37 < x < 709`.
///
/// Proof (`|x| >= 2^-6`). `v = y·2^m` (exact scaling: `−54 <= m <= 1022`, `y.lo·2^m` normal or 0)
/// is `e^x` within `2^m·`[`exp_err`]. The −1 is folded in by `w = two_sum(v.hi, −1)` (exact) and
/// `z = Fast2Sum(w.hi, w.lo + v.lo)`: `|e^x − 1| >= 2^-6·0.99`, so `|w.hi| >= 2^-6.02`, and
/// `|v.hi| <= 65·|w.hi|` (`e^a/|e^a − 1|` at `a = 2^-6`), so `|w.lo + v.lo| <= 2^-46.9·|w.hi|`:
/// the Fast2Sum is exact and its one rounding is below `2^-99.9·|z.hi|` ([`R96`]).
$(#[$a])*
$(#[$p])*
pub fn expm1_nearest(x: f64) -> Option<f64> {
    let a = dd::abs(x);
    if !(TINY..709.0).contains(&a) || x <= -37.0 {
        return None;
    }
    if a < SMALL {
        let (y, eps) = expm1_series(x);
        return round(y, eps, 0);
    }
    let kf = dd::nearest_int(x * f64::from_bits(crate::coeffs::tables::SCALES[0]));
    let (y, m, tail) = $k::exp_kernel(crate::fast64::reduce_exp(x, kf), dd::to_i32(kf))?;
    let s = dd::pow2(m);
    let (vh, vl) = (y.hi * s, y.lo * s);
    let w = two_sum(vh, -1.0);
    let z = fast_two_sum(w.hi, w.lo + vl);
    round(z, exp_err(y, tail) * s + R96 * dd::abs(z.hi), 0)
}

/// `ln(1 + x)` for the in-place entry: `−1 < x < 2^960`, `|x| >= 2^-60`.
///
/// Proof. `|x| < 2^-7`: the series of `fast64::log_series` with `r = x` exactly (`rl = 0`):
/// truncation below `2^-80·|x|`, the tail's evaluation and carry below `6u·|T|`; the head exact.
/// Otherwise `1 + x = w.hi + w.lo` exactly (`two_sum`), `w.hi` positive normal and not 1, and
/// `ln(1 + x) = ln w.hi + ln(1 + d0)` with `d0 = w.lo/w.hi`, `|d0| <= u`. `fast64::log_kernel`
/// gives `ln w.hi` within `fast64::log_eps`; `d = RN(d0)` is within
/// `d0²/2 + u·|d0| <= 2^-105` of `ln(1 + d0)`; `z = Fast2Sum(y.hi, y.lo + d)` is exact
/// (`|y.hi| >= 2^-7.01 > 2^-52`) and its rounding is below `2^-106·(|y.hi| + 1)`. With
/// `|z.hi| >= 2^-7.1` all of that is below `2^-96·|z.hi|`. `x < 2^960` keeps `d` normal or 0.
$(#[$a])*
$(#[$p])*
pub fn log1p_nearest(x: f64) -> Option<f64> {
    if !(x > -1.0 && x < LOG1P_MAX) || dd::abs(x) < TINY {
        return None;
    }
    if dd::abs(x) < SMALL_LOG {
        const C: [f64; 8] = [1.0 / 3.0, -1.0 / 4.0, 1.0 / 5.0, -1.0 / 6.0, 1.0 / 7.0, -1.0 / 8.0, 1.0 / 9.0, -1.0 / 10.0];
        let q = C[0] + x * (C[1] + x * (C[2] + x * (C[3] + x * (C[4] + x * (C[5] + x * (C[6] + x * C[7]))))));
        let s = $prod(x, x);
        let tail = x * s.hi * q;
        let a = two_sum(x, -0.5 * s.hi);
        let y = fast_two_sum(a.hi, a.lo + (tail - 0.5 * s.lo));
        return round(y, TAIL * dd::abs(tail) + R70 * dd::abs(y.hi), 0);
    }
    let w = two_sum(1.0, x);
    let (y, tail) = $k::log_kernel(w.hi)?;
    let z = fast_two_sum(y.hi, y.lo + w.lo / w.hi);
    round(z, crate::fast64::log_eps(y, tail) + R96 * dd::abs(z.hi), 0)
}

/// `∛x` for the in-place entry: `x` normal and finite (nonzero), zero divisions.
///
/// Proof. `|x| = 2^(3q)·z`, `z = m·2^rem in [1, 8)` by unsigned division of the biased exponent
/// `eb` by 3 (`1023 = 3·341`, so `q = eb/3 − 341` is exact floor). `g0 = CBRT_INV_M[idx]·CBRT_INV_S[rem]`
/// has `|h| = |1 − z·g0³| < 2^-8`; one Estrin degree-3 Halley step gives `g1` within `2^-34.7` of
/// `z^(-1/3)`. Then `y = z·g1²` is within `2^-33.7` of `∛z`, `rho = z − y³` is exact to `2^-104·z`
/// (Sterbenz + `$prod`), and `d = rho·((1/3)·g1²)` approximates `rho/(3y²)` with zero divisions:
/// `|∛z − (y + d)| < 2^-65.3·y`. The two-sided test with `RHO_CBRT = 2^-64` certifies `RN(∛z) = lo`
/// and raises inexact; low 35 bits clear declines exact cubes (at most 18 significant bits).
$(#[$a])*
$(#[$p])*
pub fn cbrt_nearest(x: f64) -> Option<f64> {
    let xb = x.to_bits();
    let b = xb & 0x7fff_ffff_ffff_ffff;
    if b.wrapping_sub(0x0010_0000_0000_0000) >= 0x7ff0_0000_0000_0000 - 0x0010_0000_0000_0000 {
        return None;
    }
    let eb = u32::try_from(b >> 52).unwrap_or(1023);
    let qb = eb / 3;
    let rem = eb - 3 * qb;
    let zb = (b & 0x000f_ffff_ffff_ffff) | (u64::from(1023 + rem) << 52);
    let z = f64::from_bits(zb);
    let idx = usize::try_from((b >> 45) & 127).unwrap_or(0);
    let g0 = CBRT_INV_M[idx] * CBRT_INV_S[usize::try_from(rem).unwrap_or(0)];
    let h = $fnma(z * g0, g0 * g0, 1.0);
    let h2 = h * h;
    let g1 = g0 * $ma(h2, $ma(h, 14.0 / 81.0, 2.0 / 9.0), $ma(h, 1.0 / 3.0, 1.0));
    let g1_2 = g1 * g1;
    let y = z * g1_2;
    let inv3 = (1.0 / 3.0) * g1_2;
    let sq = $prod(y, y);
    let c = $prod(sq.hi, y);
    let rho = $fnma(sq.lo, y, (z - c.hi) - c.lo);
    let d = rho * inv3;
    let err = y * RHO_CBRT;
    let lo = y + (d - err);
    if lo == y + (d + err) && lo.to_bits() & 0x0000_0007_ffff_ffff != 0 {
        let sc = f64::from_bits((u64::from(qb + 682) << 52) | (xb & (1u64 << 63)));
        return Some(lo * sc);
    }
    None
}
    };
}

/// The kernels of the plain build (`$k` of `entries!`).
mod kern {
    pub(crate) use crate::fast64::{exp_kernel, log_kernel};
}

entries!(#[inline(always)]; ; kern; dd::two_prod; ma; fnma);

/// The FMA build of the entries (bit-identical results, module doc). Callable only on a CPU with
/// FMA and the OS-enabled AVX state; the boundary selects it once at startup (`dispatch::fma`).
// ARCH(x86_64): the run-time FMA build (D-10.25); FMA is base ISA on aarch64, so one build there
#[cfg(target_arch = "x86_64")]
pub(super) mod fused {
    use super::{exp_err, fast_two_sum, round, two_sum, Dd, CBRT_INV_M, CBRT_INV_S, LOG1P_MAX, R70, R96, RHO_CBRT, SMALL, SMALL_LOG, TAIL, TINY};
    use crate::dd;
    // ARCH(x86_64): the scalar FMA intrinsics
    use core::arch::x86_64::{_mm_cvtsd_f64, _mm_fmadd_sd, _mm_fnmadd_sd, _mm_set_sd};

    /// `a·b + c` in one rounding.
    #[target_feature(enable = "fma")]
    #[inline]
    fn ma(a: f64, b: f64, c: f64) -> f64 {
        _mm_cvtsd_f64(_mm_fmadd_sd(_mm_set_sd(a), _mm_set_sd(b), _mm_set_sd(c)))
    }

    /// `c − a·b` in one rounding.
    #[target_feature(enable = "fma")]
    #[inline]
    fn fnma(a: f64, b: f64, c: f64) -> f64 {
        _mm_cvtsd_f64(_mm_fnmadd_sd(_mm_set_sd(a), _mm_set_sd(b), _mm_set_sd(c)))
    }

    /// The kernels of the FMA build.
    mod kern {
        pub(crate) use crate::fast64::fused::{exp_kernel, log_kernel};
    }

    entries!(#[target_feature(enable = "fma")] #[inline];
        #[doc = ""] #[doc = "# Safety"] #[doc = ""]
        #[doc = "The CPU must support FMA and the OS must save the AVX state (the `#[target_feature]` contract)."];
        kern; dd::two_prod_fma; ma; fnma);
}
