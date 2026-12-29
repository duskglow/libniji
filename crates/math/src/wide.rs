//! The elementary functions of the wide formats (spec §10.3, D-10.19): x87 `long double`
//! (`l`, `f64x`), and generic over any `Float` so that `_Float128` can follow on the same code.
//! Each function is evaluated in the 384-bit arithmetic of [`crate::mp`] (relative error near
//! 2^-370 for every kernel used) and rounded once into the format in the caller's direction, so
//! every result is correctly rounded in every mode unless the exact value lies within about
//! 2^-370 of a rounding boundary. The logarithms and `pow` take `ln` from [`mp::ln_atanh`],
//! whose bound is proved (absolute `< 2^(max(e, 0) + 12 − 384)` for `|ln x| < 2^e`, D-10.24):
//! as `|ln x| ≥ 2^-114` for every `x ≠ 1` of `_Float128` (`2^-65` for x87), `log`, `log2` and
//! `log10` are within `2^-257` relative and `y·ln|x|` of `pow` within `2^-244` absolute
//! (`|y·ln|x|| < 2^14` short of overflow), far inside the `2·113 + 10` bits that correct
//! rounding is claimed on. That claim rests on an estimate, not a proof: the closest approach of
//! these functions to a rounding boundary is not known for `_Float128`. Exact results do lie on
//! a boundary; they are detected and
//! computed exactly (`exp2` and `log2` at powers of two, `exp10` and `log10` at powers of ten,
//! perfect cubes, the exact powers of `pow`), and for arguments so small or large that the
//! function differs from a representable value by less than its last place: those are rounded
//! by the side of the deviation ([`beside`]), as `elem::near` does for `float` and `double`.
//!
//! The special operands, NaNs, flags and `errno` follow the `float` and `double` forms (D-10.14).

#![allow(clippy::arithmetic_side_effects, clippy::cast_possible_truncation, clippy::as_conversions)] // exponents of bounded range

use crate::elem;
use crate::float::{self, Exact, Float, Kind, Num};
use crate::fused;
use crate::mp::{self, Mp};
use crate::status::{Rounding, Status};
use crate::trig::elem_round_below;
use crate::wide_core::{self, V};
use crate::wide_dd;
use crate::wide_int;
use crate::wide_int_el;

/// The fast tiers of the exponentials and logarithms in order: the integer fixed-point tier
/// (x87 only, D-10.73), then the double-double tier; `None` leaves the 384-bit route.
fn tiers<F: Float>(k: wide_dd::Kernel, n: &Num, mode: Rounding) -> Option<(F, Status)> {
    wide_int_el::eval::<F>(k, n, mode)
        .or_else(|| wide_int::quad::explog::eval::<F>(k, n, mode))
        .or_else(|| wide_dd::eval::<F>(k, n, mode))
}

/// The value of a finite or zero operand.
pub(crate) fn value(n: &Num) -> Mp {
    if n.kind == Kind::Zero { Mp::ZERO } else { Mp::from_u128(n.neg, n.sig, i64::from(n.exp)) }
}

/// The value as an `f64` estimate for range decisions (saturating).
fn est(n: &Num) -> f64 {
    value(n).to_f64()
}

/// Final IEEE-754 rounding of a 384-bit estimate with overflow/underflow status.
fn approx<F: Float>(v: Mp, mode: Rounding) -> (F, Status) {
    mp::round::<F>(v, mode)
}

/// An exact result (at most 128 significant bits; zero gives +0).
fn exact<F: Float>(v: Mp, mode: Rounding) -> (F, Status) {
    if v.is_zero() {
        return (float::zero(false), Status::OK);
    }
    mp::round_exact::<F>(v, mode)
}

/// The exact value `v` (at most 120 significant bits, nonzero) moved by an amount far below its
/// last place, away from zero when `larger` and toward it otherwise: the result of a function
/// whose deviation from `v` the 384-bit evaluation cannot resolve or need not.
pub(crate) fn beside<F: Float>(v: Mp, larger: bool, mode: Rounding) -> (F, Status) {
    let sig = (u128::from(v.m[mp::LIMBS - 1]) << 64) | u128::from(v.m[mp::LIMBS - 2]);
    let exp = (v.exp - 128).clamp(-(1 << 30), 1 << 30) as i32;
    let sig = if larger { sig } else { sig - 1 };
    let (r, flags) = float::round::<F>(Exact { neg: v.neg, sig, exp, sticky: true }, mode);
    (r, float::range_errno(r, Status::flags(flags)))
}

/// `x(1 + δ)` for a tiny `δ` of known sign (`grows`: `|f(x)| > |x|`).
fn near_x<F: Float>(n: &Num, grows: bool, mode: Rounding) -> (F, Status) {
    beside(value(n), grows, mode)
}

/// `±1` moved by a tiny amount (`larger`: magnitude above 1).
pub(crate) fn near_one<F: Float>(neg: bool, larger: bool, mode: Rounding) -> (F, Status) {
    let one = Mp::from_i64(1);
    beside(if neg { one.neg() } else { one }, larger, mode)
}

/// `|x| < 2^-(PREC/2 + 2)`: `x(1 + c·x²)` (c of order 1) is within a quarter of `x`'s last place
/// of `x`.
fn cubic_tiny<F: Float>(n: &Num) -> bool {
    n.top() < -((F::PREC as i32) / 2 + 2)
}

/// `|x| < 2^-(PREC + 3)`: `1 + c·x` (c below 4) is within a quarter of the last place under 1.
fn linear_tiny<F: Float>(n: &Num) -> bool {
    n.top() < -(F::PREC as i32 + 3)
}

fn signed(v: Mp, neg: bool) -> Mp {
    if neg { v.neg() } else { v }
}

pub(crate) fn one<F: Float>(neg: bool) -> F {
    float::pack(neg, 1, 0)
}

// ------------------------------------------------------------------------------------------
// Exponentials and logarithms.
// ------------------------------------------------------------------------------------------

/// Special operands of the exponentials: NaN, ±∞ (−∞ gives `-1` or `+0`), ±0 (1, or `x`).
fn exp_special<F: Float>(x: F, neg_inf_is_minus_one: bool, zero_is_x: bool) -> Result<Num, (F, Status)> {
    let n = float::decode(x);
    if let Some(r) = elem::nan_in(&n) {
        return Err(r);
    }
    match n.kind {
        Kind::Inf if n.neg => Err((if neg_inf_is_minus_one { one(true) } else { float::zero(false) }, Status::OK)),
        Kind::Inf => Err((x, Status::OK)),
        Kind::Zero if zero_is_x => Err((x, Status::OK)),
        Kind::Zero => Err((one(false), Status::OK)),
        _ => Ok(n),
    }
}

/// The magnitude of `v` beyond which `e^v` overflows (above the largest finite value) or
/// underflows completely (below half the smallest subnormal, 2^(1 − EMAX − PREC)) in the format:
/// (EMAX + PREC + 2)·ln 2, a factor 4 beyond that half. About 11401.6 for x87 `long double` (smallest
/// subnormal 2^-16445) and 11435.7 for `_Float128` (2^-16494, whose subnormals reach e^-11433:
/// the x87 cut-off would flush them).
pub(crate) fn exp_limit<F: Float>() -> f64 {
    f64::from(F::EMAX + F::PREC as i32 + 2) * core::f64::consts::LN_2
}

/// `e^v`, with arguments beyond ±[`exp_limit`] overflowing or underflowing completely.
fn exp_of<F: Float>(v: Mp, mode: Rounding) -> (F, Status) {
    let e = v.to_f64();
    if e > exp_limit::<F>() {
        return elem::overflow(false, mode);
    }
    if e < -exp_limit::<F>() {
        return elem::underflow(false, mode);
    }
    approx(mp::exp(v), mode)
}

/// Is a finite value an integer; and its value when it fits an `i64` below 2^40.
pub(crate) fn integer(n: &Num) -> (bool, Option<i64>) {
    if n.kind == Kind::Zero {
        return (true, Some(0));
    }
    if n.exp >= 0 {
        let small = n.top() < 40;
        return (true, small.then(|| ((n.sig << n.exp) as i64) * if n.neg { -1 } else { 1 }));
    }
    let f = n.exp.unsigned_abs();
    if f >= 128 || n.sig & ((1u128 << f) - 1) != 0 {
        return (false, None);
    }
    let v = n.sig >> f;
    (true, (v < 1 << 40).then(|| (v as i64) * if n.neg { -1 } else { 1 }))
}

/// `exp(x)` = e^x.
pub fn exp<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    let n = match exp_special(x, false, false) {
        Ok(n) => n,
        Err(r) => return r,
    };
    if linear_tiny::<F>(&n) {
        return near_one(false, !n.neg, mode);
    }
    if let Some(r) = tiers::<F>(wide_dd::Kernel::Exp, &n, mode) {
        return r;
    }
    exp_of(value(&n), mode)
}

/// [`exp`], [`exp2`] or [`exp10`] (kernel `k`) where it needs no SSE arithmetic: the special
/// operands and the integer tier ([`wide_int_el`]), so it runs in any MXCSR and gives the same
/// result and flags in all of them (the slim `long double` head, D-10.140, D-10.142). `None`
/// where the full function settles the operand itself (exact results at integers, tiny
/// arguments) or goes on to another tier (overflow and underflow are refused by the tier's
/// rounding).
#[inline(always)]
fn exp_family_any<F: Float>(k: wide_dd::Kernel, x: F, mode: Rounding) -> Option<(F, Status)> {
    let n = match exp_special(x, false, false) {
        Ok(n) => n,
        Err(r) => return Some(r),
    };
    let settled = match k {
        wide_dd::Kernel::Exp10 => integer(&n).0 || n.top() < -(F::PREC as i32 + 4),
        wide_dd::Kernel::Exp2 => integer(&n).0 || linear_tiny::<F>(&n),
        _ => linear_tiny::<F>(&n),
    };
    if settled {
        return None;
    }
    wide_int_el::eval::<F>(k, &n, mode)
}

/// Integer-tier `e^x` safe under arbitrary caller MXCSR without SSE arithmetic (D-10.140).
pub fn exp_any_mxcsr<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    exp_family_any(wide_dd::Kernel::Exp, x, mode)
}

/// Integer-tier `2^x` safe under arbitrary caller MXCSR without SSE arithmetic (D-10.140).
pub fn exp2_any_mxcsr<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    exp_family_any(wide_dd::Kernel::Exp2, x, mode)
}

/// Integer-tier `10^x` safe under arbitrary caller MXCSR without SSE arithmetic (D-10.140).
pub fn exp10_any_mxcsr<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    exp_family_any(wide_dd::Kernel::Exp10, x, mode)
}

/// `exp2(x)` = 2^x; exact for integral `x`.
pub fn exp2<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    let n = match exp_special(x, false, false) {
        Ok(n) => n,
        Err(r) => return r,
    };
    if n.top() >= 14 {
        let e = est(&n);
        if e > 20_000.0 {
            return elem::overflow(false, mode);
        }
        if e < -20_000.0 {
            return elem::underflow(false, mode);
        }
    }
    if let (true, Some(k)) = integer(&n) {
        return exact(Mp::from_i64(1).ldexp(k), mode);
    }
    if linear_tiny::<F>(&n) {
        return near_one(false, !n.neg, mode);
    }
    if let Some(r) = tiers::<F>(wide_dd::Kernel::Exp2, &n, mode) {
        return r;
    }
    exp_of(value(&n).mul(mp::ln2()), mode)
}

/// `exp10(x)` = 10^x; exact for the integral `x` from 1 to 55 (5^x fits 128 bits: representable
/// up to 27 for x87 `long double` and 48 for `_Float128`, 5^48 < 2^113, and rounded exactly above).
pub fn exp10<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    let n = match exp_special(x, false, false) {
        Ok(n) => n,
        Err(r) => return r,
    };
    if n.top() >= 12 {
        let e = est(&n);
        if e > 6_000.0 {
            return elem::overflow(false, mode);
        }
        if e < -6_000.0 {
            return elem::underflow(false, mode);
        }
    }
    if let (true, Some(k @ 1..=55)) = integer(&n) {
        let five = (0..k).fold(1u128, |p, _| p * 5);
        return exact(Mp::from_u128(false, five, k), mode);
    }
    if n.top() < -(F::PREC as i32 + 4) {
        return near_one(false, !n.neg, mode);
    }
    if let Some(r) = tiers::<F>(wide_dd::Kernel::Exp10, &n, mode) {
        return r;
    }
    exp_of(value(&n).mul(mp::ln10()), mode)
}

/// `expm1(x)` = e^x − 1, accurate near 0.
pub fn expm1<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    let n = match exp_special(x, true, true) {
        Ok(n) => n,
        Err(r) => return r,
    };
    if n.top() >= 5 {
        let e = est(&n);
        if e > 11_400.0 {
            return elem::overflow(false, mode);
        }
        if e < -(F::PREC as f64) * 0.7 - 6.0 {
            // e^x below a quarter of the last place under 1: −1 plus a tiny positive amount.
            return near_one(true, false, mode);
        }
    }
    if linear_tiny::<F>(&n) {
        // x + x²/2: above x.
        return near_x(&n, !n.neg, mode);
    }
    if let Some(r) = tiers::<F>(wide_dd::Kernel::Expm1, &n, mode) {
        return r;
    }
    approx(mp::exp(value(&n)).sub(Mp::from_i64(1)), mode)
}

/// Special operands of the logarithms: NaN, negative (domain), ±0 (pole), +∞. The callers pass
/// `positive_nan` for x87 `long double` only: glibc's `logl`, `log2l` and `log10l` return a
/// positive domain NaN, its `logf128`, `log2f128` and `log10f128` the default negative one
/// (probe, D-10.19).
fn log_special<F: Float>(x: F, positive_nan: bool) -> Result<Num, (F, Status)> {
    let n = float::decode(x);
    if let Some(r) = elem::nan_in(&n) {
        return Err(r);
    }
    match n.kind {
        Kind::Zero => Err(elem::pole(true)),
        _ if n.neg => Err(if positive_nan { elem::domain_pos() } else { elem::domain() }),
        Kind::Inf => Err((x, Status::OK)),
        _ => Ok(n),
    }
}

/// The odd part of a finite nonzero value and the exponent of 2: `|x| = odd · 2^e`.
fn odd_part(n: &Num) -> (u128, i64) {
    let tz = n.sig.trailing_zeros();
    (n.sig >> tz, i64::from(n.exp) + i64::from(tz))
}

/// `log(x)` = ln x. Its domain NaN is positive (glibc's `logl`, D-10.19).
pub fn log<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    let n = match log_special(x, F::EXPLICIT) {
        Ok(n) => n,
        Err(r) => return r,
    };
    if odd_part(&n) == (1, 0) {
        return (float::zero(false), Status::OK);
    }
    if let Some(r) = tiers::<F>(wide_dd::Kernel::Log, &n, mode) {
        return r;
    }
    approx(mp::ln_atanh(value(&n)), mode)
}

/// [`log`] where it needs no SSE arithmetic, as [`exp_any_mxcsr`].
pub fn log_any_mxcsr<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    let n = match log_special(x, F::EXPLICIT) {
        Ok(n) => n,
        Err(r) => return Some(r),
    };
    if odd_part(&n) == (1, 0) {
        return Some((float::zero(false), Status::OK));
    }
    wide_int_el::eval::<F>(wide_dd::Kernel::Log, &n, mode)
}

/// `log2(x)`; exact for powers of two. Its domain NaN is positive (glibc's `log2l`, D-10.19).
pub fn log2<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    let n = match log_special(x, F::EXPLICIT) {
        Ok(n) => n,
        Err(r) => return r,
    };
    let (odd, e) = odd_part(&n);
    if odd == 1 {
        return exact(Mp::from_i64(e), mode);
    }
    if let Some(r) = tiers::<F>(wide_dd::Kernel::Log2, &n, mode) {
        return r;
    }
    approx(mp::ln_atanh(value(&n)).div(mp::ln2()), mode)
}

/// `log10(x)`; exact for the powers of ten the format holds.
pub fn log10<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    let n = match log_special(x, F::EXPLICIT) {
        Ok(n) => n,
        Err(r) => return r,
    };
    // x = 10^k = 5^k·2^k exactly iff its odd part is 5^e and its power of two is e (5^55 is
    // the largest power of 5 below 2^128; no wider odd part exists): one comparison, no scan.
    let (odd, e) = odd_part(&n);
    if let Some(five) = u32::try_from(e).ok().filter(|&k| k <= 55).and_then(|k| 5u128.checked_pow(k))
        && odd == five {
            return exact(Mp::from_i64(e), mode);
        }
    if let Some(r) = tiers::<F>(wide_dd::Kernel::Log10, &n, mode) {
        return r;
    }
    approx(mp::ln_atanh(value(&n)).div(mp::ln10()), mode)
}

/// `log1p(x)` = ln(1 + x), accurate near 0.
pub fn log1p<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    let n = float::decode(x);
    if let Some((r, st)) = elem::nan_in(&n) {
        // glibc's `log1pf128` returns a NaN operand with its sign cleared (probe, D-10.19); the
        // x87 form keeps it.
        return (if F::EXPLICIT { r } else { float::with_sign(r, false) }, st);
    }
    match n.kind {
        Kind::Zero => return (x, Status::OK),
        Kind::Inf if !n.neg => return (x, Status::OK),
        Kind::Inf => return elem::domain(),
        _ => {}
    }
    if n.neg && n.top() >= 0 {
        return if odd_part(&n) == (1, 0) { elem::pole(true) } else { elem::domain() };
    }
    if linear_tiny::<F>(&n) {
        // x − x²/2: below x.
        return near_x(&n, n.neg, mode);
    }
    if let Some(r) = tiers::<F>(wide_dd::Kernel::Log1p, &n, mode) {
        return r;
    }
    approx(mp::ln1p(value(&n)), mode)
}

// ------------------------------------------------------------------------------------------
// Powers and roots.
// ------------------------------------------------------------------------------------------

/// Whether finite `b` is an integer, and whether it is an odd integer.
fn pow_y_parity(b: &Num) -> (bool, bool) {
    if b.kind != Kind::Finite {
        return (false, false);
    }
    let (int, _) = integer(b);
    // The units bit: bit -exp of sig.
    let odd = int && b.exp <= 0 && b.exp > -128 && (b.sig >> b.exp.unsigned_abs()) & 1 == 1;
    (int, odd)
}

/// Non-finite, zero, and negative-base non-integer cases of [`pow`].
fn pow_nonfinite<F: Float>(a: &Num, ax: &Num, b: &Num, neg: bool, y_int: bool) -> Option<(F, Status)> {
    // y = ±∞.
    if b.kind == Kind::Inf {
        let unit = ax.kind == Kind::Finite && odd_part(ax) == (1, 0);
        let below = ax.kind == Kind::Zero || (ax.kind == Kind::Finite && ax.top() < 0);
        let r = if unit {
            one(false)
        } else if below == b.neg {
            float::inf(false)
        } else {
            float::zero(false)
        };
        return Some((r, Status::OK));
    }
    // x = ±0.
    if a.kind == Kind::Zero {
        return Some(if b.neg { elem::pole(neg) } else { (float::zero(neg), Status::OK) });
    }
    // x = ±∞.
    if a.kind == Kind::Inf {
        return Some((if b.neg { float::zero(neg) } else { float::inf(neg) }, Status::OK));
    }
    if a.neg && !y_int {
        return Some(elem::domain());
    }
    None
}

/// Directly computable finite cases of [`pow`]: `y = ±1, 1/2`, powers of two, and dyadic exact
/// powers (pure integer arithmetic).
fn pow_exact_cases<F: Float>(x: F, ax: &Num, b: &Num, neg: bool, mode: Rounding) -> Option<(F, Status)> {
    // The exactly computable cases: y = 1, −1 and 1/2 read from y's odd part (no 384-bit value).
    match odd_part(b) {
        (1, 0) if b.neg => {
            let (v, st) = fused::div::<F, F>(one(false), x, mode);
            return Some((v, float::range_errno(v, st)));
        }
        (1, 0) => return Some((x, Status::OK)),
        (1, -1) if !b.neg => return Some(fused::sqrt::<F, F>(float::with_sign(x, false), mode)),
        _ => {}
    }
    let (odd, e) = odd_part(ax);
    if odd == 1 {
        // A power of two: 2^(e·y) is exact when e·y is an integer.
        let p = Mp::from_i64(e).mul(value(b));
        if p.exp <= 40 && p.frac().is_zero() {
            let k = p.round_i64();
            return Some(exact(signed(Mp::from_i64(1).ldexp(k), neg), mode));
        }
    }
    exact_power::<F>(ax, b, neg, mode)
}

/// Special and exact cases of [`pow`] (pure integer arithmetic, no SSE float operations): `Ok`
/// when settled, `Err((|x|, y, neg))` for the general `±|x|^y` route.
fn pow_settled<F: Float>(x: F, y: F, mode: Rounding) -> Result<(F, Status), (Num, Num, bool)> {
    let (a, b) = (float::decode(x), float::decode(y));
    let x_is_one = a.kind == Kind::Finite && !a.neg && odd_part(&a) == (1, 0);
    // x^±0 = 1 and 1^y = 1, even for a quiet NaN (IEEE 754-2019 9.2.1, C23 F.10.4.5). A signalling
    // NaN operand takes the general rule instead (IEEE 754-2019 6.2): invalid and a quiet NaN, from
    // `nan_operands` below, in both formats.
    let snan = a.kind == Kind::SNan || b.kind == Kind::SNan;
    if !snan && (b.kind == Kind::Zero || x_is_one) {
        return Ok((one(false), Status::OK));
    }
    if let Some(r) = fused::nan_operands::<F, F>(&[a, b]) {
        return Ok(r);
    }
    let (y_int, y_odd) = pow_y_parity(&b);
    let neg = a.neg && y_odd;
    let ax = Num { neg: false, ..a };
    if let Some(r) = pow_nonfinite::<F>(&a, &ax, &b, neg, y_int) {
        return Ok(r);
    }
    if let Some(r) = pow_exact_cases::<F>(x, &ax, &b, neg, mode) {
        return Ok(r);
    }
    Err((ax, b, neg))
}

/// `pow(x, y)` = x^y, with the special cases of C Annex F as the `double` form has them.
pub fn pow<F: Float>(x: F, y: F, mode: Rounding) -> (F, Status) {
    let (ax, b, neg) = match pow_settled(x, y, mode) {
        Ok(r) => return r,
        Err(rest) => rest,
    };
    // The general case: e^(y·ln|x|), on the cores (x87) and else, or when their test refuses, in
    // the 384-bit arithmetic.
    if wide_core::serves::<F>()
        && let Some(r) = pow_on_cores::<F>(&ax, &b, neg, mode)
    {
        return r;
    }
    if F::PREC == 113 && !F::EXPLICIT
        && let Some(r) = wide_int::quad::pow_cbrt::pow::<F>(&ax, &b, neg, mode)
    {
        return r;
    }
    pow_mp(&ax, &b, neg, mode)
}

/// [`pow`] where it needs no SSE arithmetic (the special and exact cases plus [`pow_on_cores`]),
/// as [`exp_any_mxcsr`]. x87 `long double` only: `None` for any other format or when the cores'
/// rounding test sends the operand to the 384-bit route.
pub fn pow_any_mxcsr<F: Float>(x: F, y: F, mode: Rounding) -> Option<(F, Status)> {
    if !wide_core::serves::<F>() {
        return None;
    }
    match pow_settled(x, y, mode) {
        Ok(r) => Some(r),
        Err((ax, b, neg)) => pow_on_cores::<F>(&ax, &b, neg, mode),
    }
}

/// `pow`'s general case in the 384-bit arithmetic: `_Float128`'s route and the cores' fallback.
pub(crate) fn pow_mp<F: Float>(ax: &Num, b: &Num, neg: bool, mode: Rounding) -> (F, Status) {
    let z = mp::ln_atanh(value(ax)).mul(value(b));
    let zf = z.to_f64();
    if zf > exp_limit::<F>() {
        return elem::overflow(neg, mode);
    }
    if zf < -exp_limit::<F>() {
        return elem::underflow(neg, mode);
    }
    if z.exp < -(F::PREC as i64 + 3) {
        // 1 + z beyond resolution: just beside ±1.
        return near_one(neg, !z.neg, mode);
    }
    approx(signed(mp::exp(z), neg), mode)
}

/// `exp_limit::<F80>()` = `(16383 + 64 + 2)·ln 2` in units of `2^-50`: for `k = 14`,
/// `|z| = (z.m >> 64)·2^-50`, allowing a pure-integer range test without SSE.
const F80_EXP_LIMIT_Q50: u64 = 0xb226_4fd8_2980_9000;

/// `pow`'s general case on the cores (D-10.138): `±e^z`, `z = y·ln|x|` from L and one product,
/// then E on the 128-bit `z`; `None` sends the caller to the 384-bit route. `|x| != 1` and `y` are
/// finite and nonzero, the exact cases are settled. Bound: L `2^-103.2` and the product `2^-126`
/// relative make `z` within `|z|·2^-103.19` absolute, which E passes on as a relative error of the
/// result (`e^d − 1` within `|d|·(1 + 2^-80)`), plus E's own `2^-110.3`: for `|z| < 2^k`, `2^(k −
/// 103.18) + 2^-110.3` relative, below `2^(k + 25) + 2^18` units of the result's last place (its
/// 128-bit significand at least `2^127`). The error of `L` is amplified by `|z|`: a fixed bound
/// would hold only for `|z| < 2^11`.
fn pow_on_cores<F: Float>(ax: &Num, b: &Num, neg: bool, mode: Rounding) -> Option<(F, Status)> {
    let z = pow_z(ax, b);
    let k = z.e + 128; // |z| < 2^k
    if k <= -67 {
        // |z| < 2^-67 (true |z| below 2^-66.9): e^z lies within a quarter of the last place of 1.
        return Some(near_one(neg, !z.neg, mode));
    }
    // |z| beyond exp_limit (11401.6 for x87, below 2^14): the result is ±∞ or rounds from below
    // half the smallest subnormal. z's error (2^-89 absolute at most) cannot move it across.
    // k = 14: |z| = (z.m >> 64)·2^-50.
    if k > 14 || (k == 14 && (z.m >> 64) as u64 > F80_EXP_LIMIT_Q50) {
        return Some(if z.neg { elem::underflow(neg, mode) } else { elem::overflow(neg, mode) });
    }
    let r = wide_core::exp(z)?; // 2^-67 <= |z| < 2^14
    if r.e + 127 > F::EMAX {
        // r >= 2^(EMAX + 1): the exact result is above (1 − 2^-89) of that, beyond the largest
        // finite value (1 − 2^-PREC of it).
        return Some(elem::overflow(neg, mode));
    }
    wide_core::round_within::<F>(r.signed(neg), mode, pow_err(z))
}

/// `z = y·ln|x|` of [`pow_on_cores`] (L, then one product), within `|z|·2^-103.19`.
pub(crate) fn pow_z(ax: &Num, b: &Num) -> V {
    wide_core::mul(wide_core::ln(ax), wide_core::of(b))
}

/// The bound of `e^z` from [`pow_z`] and E, in units of the result's last place (see
/// [`pow_on_cores`]), for `|z| < 2^14`.
pub(crate) fn pow_err(z: V) -> u64 {
    (1u64 << (z.e + 128 + 25).max(0)) + (1 << 18) + 4
}

/// `|x|^y` when it is a dyadic number of at most 128 significant bits (exactly representable or
/// not, halfway or not: it is then rounded exactly). `y = m/2^k` with `k <= 6` and `m > 1`: the
/// `2^k`-th root of `|x|` must be exact (an odd part of at most 113 bits is at most a 2^6-th
/// power), then the `m`-th power must fit. A negative `m` gives a dyadic result only for a power
/// of two, handled by the caller.
pub(crate) fn exact_power<F: Float>(ax: &Num, b: &Num, neg: bool, mode: Rounding) -> Option<(F, Status)> {
    if b.neg {
        return None;
    }
    let (ym, yk) = {
        let tz = b.sig.trailing_zeros();
        let (m, e) = (b.sig >> tz, i64::from(b.exp) + i64::from(tz));
        if e >= 0 {
            if e > 8 {
                return None;
            }
            (m << e, 0)
        } else {
            (m, -e)
        }
    };
    if yk > 6 || ym > 200 {
        return None;
    }
    // Pure-integer exact 2^yk-th root of |x| = odd·2^e: an odd integer times 2^e is an exact
    // dyadic square iff e is even and odd is a perfect square (no SSE float arithmetic).
    let (mut odd, mut e) = odd_part(ax);
    for _ in 0..yk {
        if e & 1 != 0 {
            return None;
        }
        let s = odd.isqrt();
        if s * s != odd {
            return None;
        }
        odd = s;
        e /= 2;
    }
    let mut p: u128 = 1;
    for _ in 0..ym {
        p = p.checked_mul(odd)?;
    }
    let ex = e.checked_mul(ym as i64)?;
    Some(exact(Mp::from_u128(neg, p, ex), mode))
}

/// Double-double first tier for x87 `cbrtl`: splits `|x| = m · 2^(3q)` with `m in [1, 8)`
/// exact as a `Dd`, seeds `y` with a degree-3 Chebyshev polynomial plus one Halley and one
/// Newton step in `f64` (within `2^-52.4`), refines once with an exact double-double residual
/// (within `2^-104.1`), and applies Ziv's rounding test at `b = 96`. Perfect cubes land within
/// `2^-104` of an exact representable value, so `decide` declines and the 384-bit path settles
/// their exactness.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_wrap)]
fn f80_cbrt_dd<F: Float>(n: &Num, mode: Rounding) -> Option<(F, Status)> {
    const C0: f64 = f64::from_bits(0x3ff2_32dc_e1cb_6a78);
    const C1: f64 = f64::from_bits(0x3fc0_8b32_c79e_6525);
    const C2: f64 = f64::from_bits(0xbf7e_35c8_cb11_1c60);
    const C3: f64 = f64::from_bits(0x3f47_02d5_51bd_f691);
    const CBRT2_1: f64 = f64::from_bits(0x3ff4_28a2_f98d_728b);
    const CBRT2_2: f64 = f64::from_bits(0x3ff9_65fe_a53d_6e3d);
    let sig = u64::try_from(n.sig).ok()?;
    if sig == 0 {
        return None;
    }
    let lz = sig.leading_zeros() as i32;
    let s64 = sig << lz;
    let top = n.exp + 63 - lz;
    let q = top.div_euclid(3);
    let rem = top.rem_euclid(3);
    let u = ((s64 >> 11) as f64) * crate::dd::pow2(-52);
    let hi = ((s64 >> 11) as f64) * crate::dd::pow2(rem - 52);
    let lo = ((s64 & 0x7ff) as f64) * crate::dd::pow2(rem - 63);
    let m_dd = crate::dd::fast_two_sum(hi, lo);
    let t = 2.0 * u - 3.0;
    let t2 = t * t;
    let scale = match rem {
        0 => 1.0,
        1 => CBRT2_1,
        _ => CBRT2_2,
    };
    let mut y = (C0 + C1 * t + C2 * (2.0 * t2 - 1.0) + C3 * t * (4.0 * t2 - 3.0)) * scale;
    let y3 = y * y * y;
    y = y * (y3 + 2.0 * m_dd.hi) / (2.0 * y3 + m_dd.hi);
    y -= (y * y * y - m_dd.hi) / (3.0 * y * y);
    let y2 = crate::dd::two_prod(y, y);
    let y3_dd = y2.mul_f64(y);
    let diff = m_dd.sub(y3_dd);
    let corr = diff.hi / (3.0 * y2.hi);
    let r = crate::dd::fast_two_sum(y, corr);
    let r = if n.neg { r.neg() } else { r };
    wide_dd::decide::<F>(r, q, 96, mode)
}

/// 384-bit fallback for `cbrt`.
fn cbrt_mp<F: Float>(n: &Num, mode: Rounding) -> (F, Status) {
    // |x| = m · 2^(3q) with m in [1, 8).
    let top = i64::from(n.top());
    let q = top.div_euclid(3);
    let m = value(&Num { neg: false, ..*n }).ldexp(-3 * q);
    let mf = m.to_f64();
    let mut y = 1.5;
    for _ in 0..8 {
        y -= (y * y * y - mf) / (3.0 * y * y);
    }
    // Newton's iteration in 384 bits: 53, 106, 212, 424 bits.
    let mut r = Mp::from_f64(y);
    for _ in 0..4 {
        let r2 = r.sqr();
        r = r.sub(r2.mul(r).sub(m).div(r2.mul_u64(3)));
    }
    // A perfect cube: c³ = m exactly for the root rounded to 120 bits.
    let c = r.round_bits(120);
    if c.sqr().mul(c) == m {
        return exact(signed(c.ldexp(q), n.neg), mode);
    }
    approx(signed(r.ldexp(q), n.neg), mode)
}

/// `cbrt(x)`, the real cube root; exact for perfect cubes.
pub fn cbrt<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    let n = float::decode(x);
    if let Some(r) = elem::nan_in(&n) {
        return r;
    }
    if n.kind != Kind::Finite {
        return (x, Status::OK);
    }
    if F::PREC == 64 && F::EXPLICIT
        && let Some(r) = f80_cbrt_dd::<F>(&n, mode)
    {
        return r;
    }
    if F::PREC == 113 && !F::EXPLICIT
        && let Some(r) = wide_int::quad::pow_cbrt::cbrt::<F>(&n, mode)
    {
        return r;
    }
    cbrt_mp(&n, mode)
}

// ------------------------------------------------------------------------------------------
// Trigonometric functions.
// ------------------------------------------------------------------------------------------

/// The special operands of `sin`, `cos`, `tan`: NaN, ±∞ (domain), ±0 (1 for `cos`, or `x`).
fn trig_special<F: Float>(x: F, zero_is_one: bool) -> Result<Num, (F, Status)> {
    let n = float::decode(x);
    if let Some(r) = elem::nan_in(&n) {
        return Err(r);
    }
    match n.kind {
        Kind::Inf => Err(elem::domain()),
        Kind::Zero if zero_is_one => Err((one(false), Status::OK)),
        Kind::Zero => Err((x, Status::OK)),
        _ => Ok(n),
    }
}

fn sin_cos_of(n: &Num) -> (Mp, Mp) {
    mp::sin_cos_wide(n.neg, n.sig, i64::from(n.exp))
}

/// `sin(x)`.
pub fn sin<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    let n = match trig_special(x, false) {
        Ok(n) => n,
        Err(r) => return r,
    };
    if cubic_tiny::<F>(&n) {
        return near_x(&n, false, mode); // x − x³/6
    }
    if let Some(r) = wide_int::sin_cos::<F>(&n, false, mode) {
        return r;
    }
    approx(sin_cos_of(&n).0, mode)
}

/// [`sin`] where it needs no SSE arithmetic (the integer tier of [`wide_int`]), as
/// [`exp_any_mxcsr`]. x87 `long double` only: `None` for any other format.
pub fn sin_any_mxcsr<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    if !F::EXPLICIT {
        return None; // `_Float128`'s tier is not part of this check
    }
    let n = match trig_special(x, false) {
        Ok(n) => n,
        Err(r) => return Some(r),
    };
    if cubic_tiny::<F>(&n) {
        return None;
    }
    wide_int::sin_cos::<F>(&n, false, mode)
}

/// `cos(x)`.
pub fn cos<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    let n = match trig_special(x, true) {
        Ok(n) => n,
        Err(r) => return r,
    };
    if cubic_tiny::<F>(&n) {
        return near_one(false, false, mode); // 1 − x²/2
    }
    if let Some(r) = wide_int::sin_cos::<F>(&n, true, mode) {
        return r;
    }
    approx(sin_cos_of(&n).1, mode)
}

/// `tan(x)`.
pub fn tan<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    let n = match trig_special(x, false) {
        Ok(n) => n,
        Err(r) => return r,
    };
    if cubic_tiny::<F>(&n) {
        return near_x(&n, true, mode); // x + x³/3
    }
    if let Some(r) = wide_int::arc::tan::<F>(&n, mode) {
        return r;
    }
    let (s, c) = sin_cos_of(&n);
    approx(s.div(c), mode)
}

/// `sincos(x)`: `(sin x, cos x)` with the flags of both, each result the one [`sin`] and [`cos`]
/// give. One reduction serves both (D-10.89): the integer tier's
/// ([`wide_int::sin_cos_pair`]), and one 384-bit evaluation for whichever results it leaves.
pub fn sincos<F: Float>(x: F, mode: Rounding) -> ((F, F), Status) {
    let n = match trig_special(x, false) {
        Ok(n) if !cubic_tiny::<F>(&n) => n,
        _ => {
            // NaN, ±∞, ±0 and the tiny operands: each function's own short path.
            let (s, st) = sin(x, mode);
            let (c, ct) = cos(x, mode);
            return ((s, c), st.and(ct));
        }
    };
    let ((s, st), (c, ct)) = match wide_int::sin_cos_pair::<F>(&n, mode) {
        (Some(s), Some(c)) => (s, c),
        (ys, yc) => {
            let (sm, cm) = sin_cos_of(&n);
            (ys.unwrap_or_else(|| approx(sm, mode)), yc.unwrap_or_else(|| approx(cm, mode)))
        }
    };
    ((s, c), st.and(ct))
}

/// `atan(x)`.
pub fn atan<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    let n = float::decode(x);
    if let Some(r) = elem::nan_in(&n) {
        return r;
    }
    match n.kind {
        Kind::Zero => return (x, Status::OK),
        Kind::Inf => return approx(signed(mp::pi().ldexp(-1), n.neg), mode),
        _ => {}
    }
    if cubic_tiny::<F>(&n) {
        return near_x(&n, false, mode); // x − x³/3
    }
    if let Some(r) = wide_int::arc::atan::<F>(&n, mode) {
        return r;
    }
    approx(signed(mp::atan(value(&n).abs()), n.neg), mode)
}

/// `asin(x)`. Its domain NaN is positive for x87 `long double` (glibc's `asinl`) and the default
/// negative one for `_Float128` (glibc's `asinf128`, D-10.19).
pub fn asin<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    asin_sqrt(x, mode, wide_int::arc::soft_sqrt)
}

/// [`asin`] with the `double` square root `sqrt` for the x87 tier (any root within `2^-52` on
/// operands in `[2^52, 2^54)`): the boundary passes `sqrtsd`, which this crate cannot issue (D-10.75).
pub fn asin_sqrt<F: Float>(x: F, mode: Rounding, sqrt: impl Fn(f64) -> f64) -> (F, Status) {
    let n = float::decode(x);
    if let Some(r) = elem::nan_in(&n) {
        return r;
    }
    match n.kind {
        Kind::Zero => return (x, Status::OK),
        Kind::Inf => return arc_domain::<F>(),
        _ => {}
    }
    if cubic_tiny::<F>(&n) {
        return near_x(&n, true, mode); // x + x³/6 (|x| < 1: no domain error)
    }
    // The tier first (it takes only 0 < |x| < 1): no 384-bit value on its path.
    if let Some(r) = wide_int::arc::asin::<F>(&n, mode, sqrt) {
        return r;
    }
    let a = value(&n).abs();
    let one = Mp::from_i64(1);
    if a.cmp_abs(one).is_gt() {
        return arc_domain::<F>();
    }
    let r = if a == one {
        mp::pi().ldexp(-1)
    } else {
        // atan(a/√((1 − a)(1 + a))), the factors exact.
        mp::atan(a.div(one.sub(a).mul(one.add(a)).sqrt()))
    };
    approx(signed(r, n.neg), mode)
}

/// The domain NaN of `asin` and `acos`: positive for x87 `long double` (glibc's `asinl`, `acosl`),
/// the default negative one for `_Float128` (glibc's `asinf128`, `acosf128`; D-10.19).
fn arc_domain<F: Float>() -> (F, Status) {
    if F::EXPLICIT { elem::domain_pos() } else { elem::domain() }
}

/// `acos(x)`. A NaN operand comes back quieted, with its sign cleared for x87 `long double`
/// (glibc's `acosl`) and kept for `_Float128` (glibc's `acosf128`, D-10.19).
pub fn acos<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    acos_sqrt(x, mode, wide_int::arc::soft_sqrt)
}

/// [`acos`] with the `double` square root `sqrt` for the x87 tier (as for [`asin_sqrt`]).
pub fn acos_sqrt<F: Float>(x: F, mode: Rounding, sqrt: impl Fn(f64) -> f64) -> (F, Status) {
    let n = float::decode(x);
    if let Some(r) = elem::nan_in(&Num { neg: n.neg && !F::EXPLICIT, ..n }) {
        return r;
    }
    if n.kind == Kind::Inf {
        return arc_domain::<F>();
    }
    // The tier first (it takes only 0 < |x| < 1): no 384-bit value on its path.
    if let Some(r) = wide_int::arc::acos::<F>(&n, mode, sqrt) {
        return r;
    }
    let v = value(&n);
    let one = Mp::from_i64(1);
    if v.cmp_abs(one).is_gt() {
        return arc_domain::<F>();
    }
    if v == one {
        return (float::zero(false), Status::OK);
    }
    if v == one.neg() {
        return approx(mp::pi(), mode);
    }
    // 2·atan(√((1 − x)/(1 + x))), the differences exact.
    approx(mp::atan(one.sub(v).div(one.add(v)).sqrt()).ldexp(1), mode)
}

/// Special and tiny-ratio cases of [`atan2`] (pure integer arithmetic): `Ok` when settled,
/// `Err((y, x))` for finite nonzero operands that reach the arc tier.
fn atan2_settled<F: Float>(y: F, x: F, mode: Rounding) -> Result<(F, Status), (Num, Num)> {
    let (b, a) = (float::decode(y), float::decode(x));
    // NaN operands: x's payload first, as glibc returns it.
    if let Some(r) = fused::nan_operands_by::<F, F>(&[b, a], fused::Pick::Order([1, 0, 2])) {
        return Ok(r);
    }
    let pi = mp::pi();
    let done = |v: Mp| approx::<F>(signed(v, b.neg), mode);
    match (b.kind, a.kind) {
        (Kind::Zero, _) => {
            return Ok(if a.neg { done(pi) } else { (y, Status::OK) });
        }
        (Kind::Inf, Kind::Inf) => {
            return Ok(done(if a.neg { pi.mul_u64(3).ldexp(-2) } else { pi.ldexp(-2) }));
        }
        (Kind::Inf, _) | (_, Kind::Zero) => return Ok(done(pi.ldexp(-1))),
        (_, Kind::Inf) => {
            return Ok(if a.neg { done(pi) } else { (float::zero(b.neg), Status::OK) });
        }
        _ => {}
    }
    if !a.neg && b.top() - a.top() < -(F::PREC as i32 + 8) {
        // |y/x| tiny, x > 0: the angle is y/x less a negligible amount in magnitude.
        let q = crate::arith::div_exact::<F>(&b, &a);
        let (v, flags) = elem_round_below::<F>(q, mode);
        return Ok((v, float::range_errno(v, Status::flags(flags))));
    }
    Err((b, a))
}

/// `atan2(y, x)`: the angle of the point (x, y), with every signed-zero and infinite quadrant
/// of C Annex F.
pub fn atan2<F: Float>(y: F, x: F, mode: Rounding) -> (F, Status) {
    let (b, a) = match atan2_settled(y, x, mode) {
        Ok(r) => return r,
        Err(ba) => ba,
    };
    if let Some(r) = wide_int::arc::atan2::<F>(&b, &a, mode) {
        return r;
    }
    approx(mp::atan2(value(&b), value(&a)), mode)
}

/// [`atan2`] where its result and flags do not depend on MXCSR (the special and tiny-ratio cases
/// are pure integer; [`wide_int::arc::atan2`] uses only normal `f64` seeds whose bounds hold in
/// every rounding direction and under FTZ/DAZ and raise at most inexact), as [`exp_any_mxcsr`].
/// x87 `long double` only: `None` for any other format or when the tier's rounding test sends the
/// operand to the 384-bit route.
pub fn atan2_any_mxcsr<F: Float>(y: F, x: F, mode: Rounding) -> Option<(F, Status)> {
    if !wide_core::serves::<F>() {
        return None;
    }
    match atan2_settled(y, x, mode) {
        Ok(r) => Some(r),
        Err((b, a)) => wide_int::arc::atan2::<F>(&b, &a, mode),
    }
}

// ------------------------------------------------------------------------------------------
// Hyperbolic functions.
// ------------------------------------------------------------------------------------------

/// NaN, ±0 and ±∞ of the odd functions that keep them (`sinh`, `asinh`, `tanh` but for ∞).
fn odd_special<F: Float>(x: F, inf_is_one: bool) -> Result<Num, (F, Status)> {
    let n = float::decode(x);
    if let Some(r) = elem::nan_in(&n) {
        return Err(r);
    }
    match n.kind {
        Kind::Zero => Err((x, Status::OK)),
        Kind::Inf if inf_is_one => Err((one(n.neg), Status::OK)),
        Kind::Inf => Err((x, Status::OK)),
        _ => Ok(n),
    }
}

// The x87 heads compose the cores of [`wide_core`] (D-10.137): each states its bound as the sum
// of the core and arithmetic bounds listed there, all below `2^-99` against the rounding test's
// `2^-92`, and ends in its one rounding test; `mp` is reached only when that test cannot decide.

/// `sinh a`, `a = |x|` exact in `[2^-34, 11400]`: `(u + u/(1 + u))/2` with `u = e^a − 1 > 0`; the
/// terms are `e^a − 1` and `1 − e^-a`, both positive (no cancellation for any `a`). Bound: `u`
/// `2^-101.8` (E); `1 + u` at most `u`'s, plus `2^-125`; the quotient adds both and `2^-101.8`
/// (div); the sum keeps the larger and adds `2^-125`: `3·2^-101.8 + 2^-123 < 2^-100.2`.
pub(crate) fn sinh_core(a: V) -> Option<V> {
    let u = wide_core::expm1(a)?;
    let q = wide_core::div(u, wide_core::add(u, wide_core::ONE));
    Some(wide_core::add(u, q).ldexp(-1))
}

/// `cosh a` as for [`sinh_core`]: `(e + 1/e)/2`, `e = e^a`. Bound: `e` `2^-110.4` (E); `1/e`
/// that and `2^-101.8` (div); the sum `2^-101.8 + 2^-110.4 + 2^-125 < 2^-101.7`.
pub(crate) fn cosh_core(a: V) -> Option<V> {
    let e = wide_core::exp(a)?;
    Some(wide_core::add(e, wide_core::div(wide_core::ONE, e)).ldexp(-1))
}

/// `tanh a`, `a` exact in `[2^-34, 23.5]`: `u/(u + 2)`, `u = e^(2a) − 1 > 0` (`2a` exact). Bound:
/// `u` `2^-101.8` (E); `u + 2` at most `u`'s plus `2^-125`; the quotient `2·2^-101.8 + 2^-101.8 +
/// 2^-125 < 2^-100.2`.
pub(crate) fn tanh_core(a: V) -> Option<V> {
    let u = wide_core::expm1(a.ldexp(1))?;
    Some(wide_core::div(u, wide_core::add(u, wide_core::TWO)))
}

/// `asinh a = ln(1 + w)`, `w = a + a²/(1 + √(1 + a²))`, `a = |x| >= 2^-34` (every term positive).
/// Bound: `a²` `2^-126`, `1 + a²` `2^-124.4`; the root `2^-100.3` plus half that; `1 + √` adds
/// `2^-125`; the quotient adds `a²`'s and `2^-101.8`: `2^-99.86`; `w` keeps it (`+2^-125`); L
/// passes it and adds `2^-101.2`: `2^-99.86 + 2^-101.2 < 2^-99.3`.
pub(crate) fn asinh_core(a: V, hw: impl Fn(f64) -> f64) -> Option<V> {
    let a2 = wide_core::mul(a, a);
    let s = wide_core::sqrt(wide_core::add(a2, wide_core::ONE), hw)?;
    let q = wide_core::div(a2, wide_core::add(s, wide_core::ONE));
    Some(wide_core::ln1p(wide_core::add(a, q)))
}

/// `acosh x = ln(1 + w)`, `w = t + √(t(2 + t))`, `t = x − 1 > 0` (exact below `2^127`, else
/// `2^-126`). Bound: `2 + t` `2^-124.4`, the product `2^-123.4`; the root `2^-100.3` plus half
/// that; `w` keeps the larger (`+2^-125`); L adds `2^-101.2`: `2^-100.3 + 2^-101.2 < 2^-99.6`.
pub(crate) fn acosh_core(t: V, hw: impl Fn(f64) -> f64) -> Option<V> {
    let s = wide_core::sqrt(wide_core::mul(t, wide_core::add(t, wide_core::TWO)), hw)?;
    Some(wide_core::ln1p(wide_core::add(t, s)))
}

/// `atanh a = ln(1 + q)/2`, `q = 2a/(1 − a)`, `a = |x|` in `[2^-34, 1)` (`1 − a` exact). Bound: the
/// quotient `2^-101.8`; L passes it and adds `2^-101.2`: `2^-100.5`.
pub(crate) fn atanh_core(a: V, one_minus_a: V) -> V {
    wide_core::ln1p(wide_core::div(a, one_minus_a).ldexp(1)).ldexp(-1)
}

/// A head's core result rounded in `mode` with the operand's sign (`odd`), or `None` for `mp`.
fn on_cores<F: Float>(v: Option<V>, neg: bool, mode: Rounding) -> Option<(F, Status)> {
    v.and_then(|v| wide_core::round::<F>(v.signed(neg), mode))
}

/// `sinh(x)`.
pub fn sinh<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    let n = match odd_special(x, false) {
        Ok(n) => n,
        Err(r) => return r,
    };
    if cubic_tiny::<F>(&n) {
        return near_x(&n, true, mode); // x + x³/6
    }
    if n.top() >= 13 && crate::dd::abs(est(&n)) > 11_400.0 {
        return elem::overflow(n.neg, mode);
    }
    if wide_core::serves::<F>()
        && let Some(r) = on_cores::<F>(sinh_core(wide_core::of(&n).signed(false)), n.neg, mode)
    {
        return r;
    }
    if F::PREC == 113 && !F::EXPLICIT
        && let Some(r) = wide_int::quad::hyper::sinh::<F>(&n, mode)
    {
        return r;
    }
    approx(signed(mp::sinh_cosh(value(&n).abs()).0, n.neg), mode)
}

/// `cosh(x)`.
pub fn cosh<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    let n = float::decode(x);
    if let Some(r) = elem::nan_in(&n) {
        return r;
    }
    match n.kind {
        Kind::Zero => return (one(false), Status::OK),
        Kind::Inf => return (float::inf(false), Status::OK),
        _ => {}
    }
    if cubic_tiny::<F>(&n) {
        return near_one(false, true, mode); // 1 + x²/2
    }
    if n.top() >= 13 && crate::dd::abs(est(&n)) > 11_400.0 {
        return elem::overflow(false, mode);
    }
    if wide_core::serves::<F>()
        && let Some(r) = on_cores::<F>(cosh_core(wide_core::of(&n).signed(false)), false, mode)
    {
        return r;
    }
    if F::PREC == 113 && !F::EXPLICIT
        && let Some(r) = wide_int::quad::hyper::cosh::<F>(&n, mode)
    {
        return r;
    }
    approx(mp::sinh_cosh(value(&n).abs()).1, mode)
}

/// `tanh(x)`.
pub fn tanh<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    let n = match odd_special(x, true) {
        Ok(n) => n,
        Err(r) => return r,
    };
    if cubic_tiny::<F>(&n) {
        return near_x(&n, false, mode); // x − x³/3
    }
    // 1 − tanh|x| = 2/(e^(2|x|) + 1) < 2^-(PREC + 2) beyond (PREC + 3)·ln2/2.
    if n.top() >= 4 && crate::dd::abs(est(&n)) > f64::from(F::PREC + 3) * 0.35 {
        return near_one(n.neg, false, mode);
    }
    if wide_core::serves::<F>()
        && let Some(r) = on_cores::<F>(tanh_core(wide_core::of(&n).signed(false)), n.neg, mode)
    {
        return r;
    }
    if F::PREC == 113 && !F::EXPLICIT
        && let Some(r) = wide_int::quad::hyper::tanh::<F>(&n, mode)
    {
        return r;
    }
    let (s, c) = mp::sinh_cosh(value(&n).abs());
    approx(signed(s.div(c), n.neg), mode)
}

/// `asinh(x)` = ln(1 + w), `w = |x| + x²/(1 + √(1 + x²))`.
pub fn asinh<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    asinh_sqrt(x, mode, wide_int::arc::soft_sqrt)
}

/// [`asinh`] with the `double` square root `sqrt` for the x87 cores (as for [`asin_sqrt`]).
pub fn asinh_sqrt<F: Float>(x: F, mode: Rounding, sqrt: impl Fn(f64) -> f64) -> (F, Status) {
    let n = match odd_special(x, false) {
        Ok(n) => n,
        Err(r) => return r,
    };
    if cubic_tiny::<F>(&n) {
        return near_x(&n, false, mode); // x − x³/6
    }
    if wide_core::serves::<F>()
        && let Some(r) = on_cores::<F>(asinh_core(wide_core::of(&n).signed(false), &sqrt), n.neg, mode)
    {
        return r;
    }
    if F::PREC == 113 && !F::EXPLICIT
        && let Some(r) = wide_int::quad::hyper::asinh::<F>(&n, mode, &sqrt)
    {
        return r;
    }
    let a = value(&n).abs();
    let one = Mp::from_i64(1);
    let a2 = a.sqr();
    let w = a.add(a2.div(one.add(one.add(a2).sqrt())));
    approx(signed(mp::ln1p(w), n.neg), mode)
}

/// `acosh(x)` = ln(1 + t + √(t(2 + t))), `t = x − 1`.
pub fn acosh<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    acosh_sqrt(x, mode, wide_int::arc::soft_sqrt)
}

/// [`acosh`] with the `double` square root `sqrt` for the x87 cores (as for [`asin_sqrt`]).
pub fn acosh_sqrt<F: Float>(x: F, mode: Rounding, sqrt: impl Fn(f64) -> f64) -> (F, Status) {
    let n = float::decode(x);
    if let Some(r) = elem::nan_in(&n) {
        return r;
    }
    if n.neg || n.kind == Kind::Zero || (n.kind == Kind::Finite && n.top() < 0) {
        return elem::domain();
    }
    if n.kind == Kind::Inf {
        return (x, Status::OK);
    }
    if odd_part(&n) == (1, 0) {
        return (float::zero(false), Status::OK);
    }
    if wide_core::serves::<F>()
        && let Some(r) = on_cores::<F>(acosh_core(wide_core::minus_one(&n), &sqrt), false, mode)
    {
        return r;
    }
    if F::PREC == 113 && !F::EXPLICIT
        && let Some(r) = wide_int::quad::hyper::acosh::<F>(&n, mode, &sqrt)
    {
        return r;
    }
    let t = value(&n).sub(Mp::from_i64(1));
    let root = t.mul(Mp::from_i64(2).add(t)).sqrt();
    approx(mp::ln1p(t.add(root)), mode)
}

/// `atanh(x)` = ½·ln(1 + 2|x|/(1 − |x|)).
pub fn atanh<F: Float>(x: F, mode: Rounding) -> (F, Status) {
    if float::decode(x).kind == Kind::Inf {
        return elem::domain();
    }
    let n = match odd_special(x, false) {
        Ok(n) => n,
        Err(r) => return r,
    };
    if n.top() >= 0 {
        return if odd_part(&n) == (1, 0) { elem::pole(n.neg) } else { elem::domain() };
    }
    if cubic_tiny::<F>(&n) {
        return near_x(&n, true, mode); // x + x³/3
    }
    if wide_core::serves::<F>() {
        let v = wide_core::one_minus(&n).map(|om| atanh_core(wide_core::of(&n).signed(false), om));
        if let Some(r) = on_cores::<F>(v, n.neg, mode) {
            return r;
        }
    }
    if F::PREC == 113 && !F::EXPLICIT
        && let Some(r) = wide_int::quad::hyper::atanh::<F>(&n, mode)
    {
        return r;
    }
    let a = value(&n).abs();
    let q = a.ldexp(1).div(Mp::from_i64(1).sub(a));
    approx(signed(mp::ln1p(q).ldexp(-1), n.neg), mode)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::F80;

    fn f80(v: f64) -> F80 {
        float::convert::<f64, F80>(v, Rounding::Nearest).0
    }

    #[test]
    fn exact_cases_are_exact() {
        let n = Rounding::Nearest;
        assert_eq!(exp2(f80(-3.0), Rounding::Up), (f80(0.125), Status::OK));
        assert_eq!(exp10(f80(22.0), Rounding::Down), (f80(1e22), Status::OK));
        assert_eq!(log2(f80(1024.0), n), (f80(10.0), Status::OK));
        assert_eq!(log10(f80(1e20), Rounding::Zero), (f80(20.0), Status::OK));
        assert_eq!(pow(f80(9.0), f80(1.5), Rounding::Down), (f80(27.0), Status::OK));
        assert_eq!(pow(f80(-3.0), f80(3.0), Rounding::Up), (f80(-27.0), Status::OK));
        assert_eq!(pow(f80(16.0), f80(0.75), Rounding::Up), (f80(8.0), Status::OK));
        // y = 1, −1 and 1/2 read from y's odd part: −1/2 is none of them.
        assert_eq!(pow(f80(-2.5), f80(1.0), n), (f80(-2.5), Status::OK));
        assert_eq!(pow(f80(-8.0), f80(-1.0), n), (f80(-0.125), Status::OK));
        assert_eq!(pow(f80(16.0), f80(-0.5), n), (f80(0.25), Status::OK));
        assert_eq!(pow(f80(2.25), f80(0.5), n), (f80(1.5), Status::OK));
        assert_eq!(cbrt(f80(-0.125), Rounding::Up), (f80(-0.5), Status::OK));
        assert_eq!(log(f80(1.0), Rounding::Down).0, f80(0.0));
        assert_eq!(acosh(f80(1.0), Rounding::Down).0, f80(0.0));
    }

    #[test]
    fn close_to_the_host() {
        let near = |a: F80, b: f64| {
            let (v, _) = float::convert::<F80, f64>(a, Rounding::Nearest);
            (v - b).abs() <= 4.0 * f64::EPSILON * b.abs()
        };
        for x in [0.3f64, -1.7, 2.5, 10.0, -0.01] {
            assert!(near(exp(f80(x), Rounding::Nearest).0, x.exp()), "exp {x}");
            assert!(near(sin(f80(x), Rounding::Nearest).0, x.sin()), "sin {x}");
            assert!(near(tan(f80(x), Rounding::Nearest).0, x.tan()), "tan {x}");
            assert!(near(sinh(f80(x), Rounding::Nearest).0, x.sinh()), "sinh {x}");
            assert!(near(cbrt(f80(x), Rounding::Nearest).0, x.cbrt()), "cbrt {x}");
            assert!(near(atan2(f80(x), f80(0.7), Rounding::Nearest).0, x.atan2(0.7)), "atan2 {x}");
            assert!(near(pow(f80(1.3), f80(x), Rounding::Nearest).0, 1.3f64.powf(x)), "pow {x}");
        }
        assert!(near(sin(f80(1e300), Rounding::Nearest).0, 1e300f64.sin()), "sin 1e300");
    }

    #[test]
    fn pow_and_atan2_any_mxcsr_match_full_and_limit_is_exact() {
        // Clauses: s10_3_c_0.
        use crate::F128;
        let q50 = (F80_EXP_LIMIT_Q50 as f64) * f64::powi(2.0, -50);
        assert_eq!(q50.to_bits(), exp_limit::<F80>().to_bits());
        let modes = [Rounding::Nearest, Rounding::Down, Rounding::Up, Rounding::Zero];
        let pow_cases = [
            (1.5, 2.5), (0.75, -1.7), (9.0, 1.5), (16.0, 0.75), (2.25, 0.5),
            (-3.0, 3.0), (-8.0, -1.0), (2.0, -3.0), (1.0, 3.7), (1000.0, 5000.0),
            (1000.0, -5000.0), (0.0, -3.0), (-2.0, 0.5),
        ];
        let atan2_cases = [
            (1.5, 2.5), (-1.5, 2.5), (1.5, -2.5), (-1.5, -2.5), (1.5, 1.5),
            (0.0, 1.0), (-0.0, 1.0), (0.0, -1.0), (1.0, 0.0), (1e-30, 1.0),
        ];
        for mode in modes {
            for (x, y) in pow_cases {
                let (fx, fy) = (f80(x), f80(y));
                assert_eq!(pow_any_mxcsr(fx, fy, mode), Some(pow(fx, fy, mode)), "pow({x}, {y}) {mode:?}");
            }
            for (y, x) in atan2_cases {
                let (fy, fx) = (f80(y), f80(x));
                assert_eq!(atan2_any_mxcsr(fy, fx, mode), Some(atan2(fy, fx, mode)), "atan2({y}, {x}) {mode:?}");
            }
        }
        let q1 = float::convert::<f64, F128>(1.5, Rounding::Nearest).0;
        assert_eq!(pow_any_mxcsr(q1, q1, Rounding::Nearest), None);
        assert_eq!(atan2_any_mxcsr(q1, q1, Rounding::Nearest), None);
    }

    /// Spec §10.3 (D-10.13): `cbrtl` double-double tier matches `cbrt_mp` bit-for-bit across all
    /// four rounding modes, exact cubes, subnormals, and extreme x87 exponents.
    #[test]
    fn f80_cbrt_matches_mp_all_modes() {
        let modes = [Rounding::Nearest, Rounding::Down, Rounding::Up, Rounding::Zero];
        let edges = [
            0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN,
            1.0, -1.0, 8.0, -8.0, 27.0, -27.0, 0.125, -0.125,
            2.0, -2.0, 3.0, -3.0, 7.999999999999999, 1e-300, -1e-300, 1e300, -1e300,
        ];
        for &v in &edges {
            let x = f80(v);
            let n = float::decode(x);
            for mode in modes {
                if n.kind == Kind::Finite {
                    assert_eq!(cbrt(x, mode), cbrt_mp(&n, mode), "cbrt({v}) {mode:?}");
                }
            }
        }
        // Subnormals, near-exact cubes (27 +- 1 ulp), and extreme exponents.
        let special = [
            F80(1),
            F80((1u128 << 79) | 1),
            F80((16387u128 << 64) | (0xd800_0000_0000_0000u128 + 1)), // 27 + 1 ulp
            F80((16387u128 << 64) | (0xd800_0000_0000_0000u128 - 1)), // 27 - 1 ulp
            F80((32766u128 << 64) | u128::from(u64::MAX)), // LDBL_MAX
            F80((1u128 << 79) | (32766u128 << 64) | u128::from(u64::MAX)),
        ];
        for x in special {
            let n = float::decode(x);
            for mode in modes {
                assert_eq!(cbrt(x, mode), cbrt_mp(&n, mode), "cbrt({x:?}) {mode:?}");
            }
        }
        let mut s = 0x1357_9bdf_2468_ace1u64;
        let mut decided = 0usize;
        let mut total = 0usize;
        for i in 0..800 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let neg = i & 1 != 0;
            let top = match i % 10 {
                0 => -16380,
                1 => -1000,
                2 => -5,
                3 => -2,
                4 => -1,
                5 => 0,
                6 => 1,
                7 => 2,
                8 => 100,
                _ => 16380,
            };
            let be = (top + 16383) as u128;
            let x = F80((u128::from(neg) << 79) | (be << 64) | u128::from(s | (1 << 63)));
            let n = float::decode(x);
            for mode in modes {
                total += 1;
                if f80_cbrt_dd::<F80>(&n, mode).is_some() {
                    decided += 1;
                }
                assert_eq!(cbrt(x, mode), cbrt_mp(&n, mode), "cbrt({x:?}) {mode:?}");
            }
        }
        assert!(decided * 100 >= total * 99, "cbrt decided {decided}/{total}");
    }

    /// Spec clause: §10.3 (_Float128 elementary functions end-to-end against 384-bit mp, D-10.19).
    #[test]
    fn f128_quad_elem_matches_mp_end_to_end() {
        use crate::F128;
        let modes = [Rounding::Nearest, Rounding::Down, Rounding::Up, Rounding::Zero];
        let q = |v: f64| float::convert::<f64, F128>(v, Rounding::Nearest).0;
        let one = Mp::from_i64(1);
        let two = Mp::from_i64(2);
        // Exact / special values across all 14 functions.
        for mode in modes {
            assert_eq!(exp2(q(-3.0), mode), (q(0.125), Status::OK));
            assert_eq!(exp10(q(30.0), mode), exact(Mp::from_u128(false, 5u128.pow(30), 30), mode));
            assert_eq!(log2(q(1024.0), mode), (q(10.0), Status::OK));
            assert_eq!(log10(q(1e20), mode), (q(20.0), Status::OK));
            assert_eq!(log1p(q(-1.0), mode), elem::pole(true));
            assert_eq!(log1p(q(-2.0), mode), elem::domain());
            assert_eq!(acosh(q(1.0), mode), (float::zero(false), Status::OK));
            assert_eq!(acosh(q(0.5), mode), elem::domain());
            assert_eq!(atanh(q(1.0), mode), elem::pole(false));
            assert_eq!(atanh(q(-1.0), mode), elem::pole(true));
            assert_eq!(atanh(q(1.5), mode), elem::domain());
            assert_eq!(cbrt(q(-27.0), mode), (q(-3.0), Status::OK));
            assert_eq!(pow(q(9.0), q(1.5), mode), (q(27.0), Status::OK));
            assert_eq!(pow(q(-3.0), q(3.0), mode), (q(-27.0), Status::OK));
        }
        // Dense grid comparing all 14 F128 entry points against 384-bit mp in all 4 modes.
        let xs = [
            -200.25, -50.25, -7.25, -1.5, -0.75, -0.125, -1e-5, -1e-20, 1e-20, 1e-5, 0.125, 0.75, 1.5, 7.25, 50.25,
            200.25,
        ];
        for &xv in &xs {
            let x = q(xv);
            let n = float::decode(x);
            let v = value(&n);
            for mode in modes {
                assert_eq!(exp2(x, mode), approx(mp::exp(v.mul(mp::ln2())), mode), "exp2({xv}) {mode:?}");
                assert_eq!(exp10(x, mode), approx(mp::exp(v.mul(mp::ln10())), mode), "exp10({xv}) {mode:?}");
                if xv > -85.0 {
                    assert_eq!(expm1(x, mode), approx(mp::exp(v).sub(one), mode), "expm1({xv}) {mode:?}");
                }
                if xv > 0.0 && odd_part(&n).0 != 1 {
                    assert_eq!(log2(x, mode), approx(mp::ln_atanh(v).div(mp::ln2()), mode), "log2({xv}) {mode:?}");
                    assert_eq!(log10(x, mode), approx(mp::ln_atanh(v).div(mp::ln10()), mode), "log10({xv}) {mode:?}");
                }
                if xv > -1.0 {
                    assert_eq!(log1p(x, mode), approx(mp::ln1p(v), mode), "log1p({xv}) {mode:?}");
                }
                let (sh, ch) = mp::sinh_cosh(v.abs());
                assert_eq!(sinh(x, mode), approx(signed(sh, n.neg), mode), "sinh({xv}) {mode:?}");
                assert_eq!(cosh(x, mode), approx(ch, mode), "cosh({xv}) {mode:?}");
                if xv.abs() < 40.0 {
                    assert_eq!(tanh(x, mode), approx(signed(sh.div(ch), n.neg), mode), "tanh({xv}) {mode:?}");
                } else {
                    assert_eq!(tanh(x, mode), near_one(n.neg, false, mode), "tanh({xv}) {mode:?}");
                }
                let a = v.abs();
                let a2 = a.sqr();
                let ash = mp::ln1p(a.add(a2.div(one.add(one.add(a2).sqrt()))));
                assert_eq!(asinh(x, mode), approx(signed(ash, n.neg), mode), "asinh({xv}) {mode:?}");
                if xv > 1.0 {
                    let t = v.sub(one);
                    let ach = mp::ln1p(t.add(t.mul(two.add(t)).sqrt()));
                    assert_eq!(acosh(x, mode), approx(ach, mode), "acosh({xv}) {mode:?}");
                }
                if xv.abs() < 1.0 {
                    let ath = mp::ln1p(a.ldexp(1).div(one.sub(a))).ldexp(-1);
                    assert_eq!(atanh(x, mode), approx(signed(ath, n.neg), mode), "atanh({xv}) {mode:?}");
                }
                assert_eq!(cbrt(x, mode), cbrt_mp(&n, mode), "cbrt({xv}) {mode:?}");
            }
        }
        // pow grid: non-exact pairs, negative bases with odd/even integer exponents, huge/tiny.
        for &(bx, by) in &[(1.3, 2.7), (0.7, -3.5), (1.0001, 5000.0), (2.5, -100.3), (-1.7, 5.0), (-1.7, 6.0)] {
            let (fx, fy) = (q(bx), q(by));
            let (a, b) = (float::decode(fx), float::decode(fy));
            let ax = Num { neg: false, ..a };
            let (_, odd) = pow_y_parity(&b);
            let neg = a.neg && odd;
            for mode in modes {
                assert_eq!(pow(fx, fy, mode), pow_mp(&ax, &b, neg, mode), "pow({bx}, {by}) {mode:?}");
            }
        }
    }
}
