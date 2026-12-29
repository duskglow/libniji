//! Powers and roots (spec §10.3): `pow`, `cbrt`, `hypot` (`sqrt` is correctly rounded in
//! `fused`).
//!
//! * `pow(x, y)` = `e^(y·ln|x|)` with `ln|x|` and the product in double-double and the sign from
//!   the parity of `y` (C Annex F special cases first). Results that are dyadic numbers of at most
//!   128 bits (powers of two, `y = ±1, 1/2`, and `y = m/2^k` with an exact `2^k`-th root and a
//!   power that fits: `wide::exact_power`) are computed exactly, so every rounding direction is
//!   right.
//! * `cbrt(x)`: Newton's iteration in `f64`, one correction in double-double; perfect cubes are
//!   recognised and exact.
//! * `hypot(x, y)`: `√(x² + y²)` from the exact sum of the exact squares, rounded once
//!   (correctly rounded in every format, without overflow or underflow in between).

#![allow(clippy::arithmetic_side_effects)] // exponents and integer parts of bounded range

use crate::arith;
use crate::dd::{self, two_prod, Dd, Residual};
use crate::elem::{self, Small};
use crate::exp_log::{exp_dd, log_dd};
use crate::fast64;
use crate::float::{self, Exact, Float, Kind, Num};
use crate::fused;
use crate::wide;
use crate::status::{Rounding, Status};

/// Is the finite `y` an integer, and an odd one?
fn integer_parity(y: f64) -> (bool, bool) {
    let n = float::decode(y);
    if n.kind != Kind::Finite {
        return (n.kind == Kind::Zero, false);
    }
    if n.exp >= 0 {
        return (true, n.exp == 0 && n.sig & 1 == 1);
    }
    let frac_bits = n.exp.unsigned_abs();
    if frac_bits >= 128 || n.sig & ((1u128 << frac_bits) - 1) != 0 {
        return (false, false);
    }
    (true, (n.sig >> frac_bits) & 1 == 1)
}

/// The odd part of a positive finite `x` and its exponent: `x = odd · 2^e`.
fn odd_part(x: f64) -> (u64, i32) {
    let n = float::decode(x);
    let tz = n.sig.trailing_zeros();
    (u64::try_from(n.sig >> tz).unwrap_or(u64::MAX), n.exp + i32::try_from(tz).unwrap_or(0))
}

/// IEEE-754 rounding of a signed dyadic integer with clamped exponent and `ERANGE` status.
fn exact_int<F: Small>(neg: bool, odd: u128, e: i64, mode: Rounding) -> (F, Status) {
    let e = i32::try_from(e.clamp(-100_000, 100_000)).unwrap_or(0);
    let (v, flags) = float::round::<F>(Exact { neg, sig: odd, exp: e, sticky: false }, mode);
    (v, float::range_errno(v, Status::flags(flags)))
}

/// `pow(x, y)` = x^y.
#[allow(clippy::too_many_lines)] // the Annex F table is long
pub fn pow<F: Small>(x: F, y: F, mode: Rounding) -> (F, Status) {
    let (a, b) = (float::decode(x), float::decode(y));
    let (xf, yf) = (x.widen(), y.widen());
    // x^±0 = 1 and 1^y = 1, even for a quiet NaN (IEEE 754-2019 9.2.1, C23 F.10.4.5). A signalling
    // NaN operand takes the general rule instead (IEEE 754-2019 6.2): invalid and a quiet NaN, from
    // `nan_operands` below.
    let snan = a.kind == Kind::SNan || b.kind == Kind::SNan;
    if !snan && (b.kind == Kind::Zero || (xf == 1.0 && a.kind == Kind::Finite)) {
        return elem::exact::<F>(1.0);
    }
    if let Some(r) = fused::nan_operands::<F, F>(&[a, b]) {
        return r;
    }
    let (y_int, y_odd) = if b.kind == Kind::Finite { integer_parity(yf) } else { (false, false) };
    let neg = a.neg && y_odd;
    // y = ±∞.
    if b.kind == Kind::Inf {
        let ax = dd::abs(xf);
        let v = if ax == 1.0 {
            1.0
        } else if (ax < 1.0) == b.neg {
            f64::INFINITY
        } else {
            0.0
        };
        return elem::exact(v);
    }
    // x = ±0.
    if a.kind == Kind::Zero {
        return if b.neg { elem::pole(neg) } else { elem::exact(if neg { -0.0 } else { 0.0 }) };
    }
    // x = ±∞.
    if a.kind == Kind::Inf {
        let v = if b.neg { 0.0 } else { f64::INFINITY };
        return elem::exact(if neg { -v } else { v });
    }
    if a.neg && !y_int {
        return elem::domain();
    }
    let ax = dd::abs(xf);
    // x = -1 (x = 1 returned above) and an integer y: (-1)^y = ±1 by y's parity, exactly. Every
    // finite y of magnitude 2^PREC or more is an even integer (`integer_parity`), so the result is
    // 1 there with no range error; the paths below would form e·y, ln|x|·y or a core call for
    // |x| = 1, which they are not built for (the double-double splitting of a huge y overflows).
    if ax == 1.0 {
        return elem::exact(if neg { -1.0 } else { 1.0 });
    }
    // The exactly computable cases.
    if yf == 1.0 {
        return (x, Status::OK);
    }
    if yf == -1.0 {
        let (v, st) = fused::div::<F, F>(elem::exact::<F>(1.0).0, x, mode);
        return (v, float::range_errno(v, st));
    }
    if yf == 0.5 {
        return fused::sqrt::<F, F>(float::with_sign(x, false), mode);
    }
    let (odd, e) = odd_part(ax);
    if odd == 1 {
        // A power of two: 2^(e·y) is exact when e·y is an integer.
        let p = two_prod(f64::from(e), yf);
        if p.lo == 0.0 && dd::nearest_int(p.hi) == p.hi && dd::abs(p.hi) < 1e6 {
            return exact_int(neg, 1, i64::from(dd::to_i32(p.hi)), mode);
        }
    }
    // Every other dyadic result of at most 128 bits (integral `y`, and `y = m/2^k` with an exact
    // `2^k`-th root, as pow(9, 1.5) = 27), computed exactly so that every direction is right.
    if let Some(r) = wide::exact_power::<F>(&Num { neg: false, ..a }, &b, neg, mode) {
        return r;
    }
    // The `double` fast path (M6-5): the correctly rounded result or `None` (then the accurate
    // path below runs unchanged). Every exact result was returned above.
    if F::PREC == 53 {
        let r = fast64::pow(ax, yf, neg, mode);
        crate::stats::record("pow", r.is_some());
        if let Some((v, st)) = r {
            return (F::narrow(v), st);
        }
    }
    // The general case: e^(y·ln|x|), its range checked before the double-double product (whose
    // splitting would overflow for huge y).
    let l = log_dd(Dd::from(ax));
    let est = l.hi * yf;
    if est > 710.0 {
        return elem::overflow(neg, mode);
    }
    if est < -746.0 {
        return elem::underflow(neg, mode);
    }
    let z = l.mul_f64(yf);
    let (v, m) = exp_dd(z);
    elem::finish(if neg { v.neg() } else { v }, m, Residual::Above, mode)
}

/// `cbrt(x)`, the real cube root.
pub fn cbrt<F: Small>(x: F, mode: Rounding) -> (F, Status) {
    let n = float::decode(x);
    if let Some(r) = elem::nan_in(&n) {
        return r;
    }
    if n.kind != Kind::Finite {
        return (x, Status::OK);
    }
    let a = dd::abs(x.widen());
    // a = 2^(3q) · m with m in [1, 8).
    let top = n.top();
    let q = top.div_euclid(3);
    let m = dd::ldexp(a, -q * 3);
    let mut y = 1.5;
    for _ in 0..7 {
        y -= (y * y * y - m) / (3.0 * y * y);
    }
    // One Newton correction in double-double: y + (m − y³)/(3y²).
    let y3 = two_prod(y, y).mul_f64(y);
    let corr = Dd::from(m).sub(y3).div(two_prod(y, y).mul_f64(3.0));
    let r = Dd::from(y).add(corr);
    // A perfect cube: c³ = |x| exactly, for the double nearest the root.
    let c = r.to_f64();
    let (oc, ec) = odd_part(c);
    let (oa, ea) = odd_part(a);
    let res = if oc < 1 << 18 && u64::pow(oc, 3) == oa && 3 * (ec + q) == ea {
        Residual::Exact
    } else {
        Residual::Above
    };
    let v = if res == Residual::Exact { Dd::from(c) } else { r };
    elem::finish(if n.neg { v.neg() } else { v }, q, res, mode)
}

/// `hypot(x, y)` = √(x² + y²), correctly rounded in every format. `hypot(±∞, y)` is +∞ even
/// for a quiet NaN `y`.
/// The `double` format (cabs, cpow and the `hypot` entry's slow path included) takes the
/// kernel `invtrig::hypot_rounded` (D-10.104) for every finite pair in every direction.
pub fn hypot<F: Float>(x: F, y: F, mode: Rounding) -> (F, Status) {
    hypot_with::<F, crate::hwop::SoftOps>(x, y, mode)
}

/// [`hypot`] with the `double` kernel's first root from `O` ([`crate::hwop::HwOps`]; the
/// boundary's `f64` entry passes its `sqrtsd`).
#[inline]
pub fn hypot_with<F: Float, O: crate::hwop::HwOps>(x: F, y: F, mode: Rounding) -> (F, Status) {
    if F::PREC == 53 {
        #[allow(clippy::as_conversions, clippy::cast_possible_truncation)] // a `double`'s 64 bits
        let (xf, yf) = (f64::from_bits(x.to_bits() as u64), f64::from_bits(y.to_bits() as u64));
        if let Some((v, st)) = crate::invtrig::hypot_rounded::<O>(xf, yf, mode) {
            return (F::from_bits(u128::from(v.to_bits())), st);
        }
    }
    if F::PREC == 64 && F::EXPLICIT
        && let Some(r) = f80_hypot_int(x, y, mode)
    {
        return r;
    }
    hypot_exact(x, y, mode)
}

/// Floor of `2^15 / sqrt((i + 1) / 64)` for `i = 16..64`: initial inverse-square-root estimate
/// for normalized 128-bit radicands in `[2^126, 2^128)`.
const RSQRT_LUT: [u16; 48] = [
    63579, 61787, 60139, 58617, 57204, 55889, 54660, 53509,
    52428, 51410, 50449, 49540, 48678, 47860, 47082, 46340,
    45633, 44957, 44310, 43690, 43096, 42525, 41976, 41448,
    40940, 40449, 39976, 39519, 39078, 38651, 38237, 37837,
    37449, 37072, 36707, 36352, 36008, 35673, 35347, 35030,
    34721, 34421, 34128, 33842, 33564, 33292, 33027, 32768,
];

/// Exact integer square root `(r, n - r^2)` for `n in [2^126, 2^128)` using pure `u64`/`u128`
/// integer arithmetic (zero floating-point operations, independent of MXCSR).
#[inline]
#[allow(clippy::as_conversions, clippy::cast_possible_truncation, clippy::indexing_slicing)]
fn isqrt_u128_norm(n: u128) -> (u64, u128) {
    let x = (n >> 64) as u64; // in [2^62, 2^64)
    let idx = ((x >> 58) - 16) as usize; // in 0..48
    let mut y = u64::from(RSQRT_LUT[idx]) << 46; // Q2.61 inverse sqrt
    for _ in 0..3 {
        let y2 = ((u128::from(y) * u128::from(y)) >> 61) as u64;
        let xy2 = ((u128::from(x) * u128::from(y2)) >> 64) as u64;
        let t = (3u64 << 61).wrapping_sub(xy2);
        y = ((u128::from(y) * u128::from(t)) >> 62) as u64;
    }
    let r0_wide = (u128::from(x) * u128::from(y)) >> 61;
    let r0 = if r0_wide > u128::from(u64::MAX) { u64::MAX } else { r0_wide as u64 };
    let sq0 = u128::from(r0) * u128::from(r0);
    let mut r = if sq0 <= n {
        let rem_hi = ((n - sq0) >> 32) as u64;
        let dr = ((u128::from(rem_hi) * u128::from(y)) >> 94) as u64;
        r0.saturating_add(dr)
    } else {
        let rem_hi = ((sq0 - n) >> 32) as u64;
        let dr = ((u128::from(rem_hi) * u128::from(y)) >> 94) as u64;
        r0.saturating_sub(dr)
    };
    let mut sq = u128::from(r) * u128::from(r);
    while sq > n {
        r -= 1;
        sq -= (u128::from(r) << 1) + 1;
    }
    while r < u64::MAX {
        let next = sq + (u128::from(r) << 1) + 1;
        if next <= n {
            r += 1;
            sq = next;
        } else {
            break;
        }
    }
    (r, n - sq)
}

/// Pure-integer exact `hypot(x, y)` for canonical normal x87 `F80` operands in the safe
/// exponent range (`1 <= eb <= 0x7ffd`): handles all four rounding modes and exact Pythagorean
/// roots/midpoints with zero floating-point operations (zero MXCSR dependence). Returns `None`
/// for zeros, subnormals, infinities, NaNs, invalid encodings, or operands near overflow.
#[inline]
#[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
fn f80_hypot_int<F: Float>(x: F, y: F, mode: Rounding) -> Option<(F, Status)> {
    let xb = x.to_bits();
    let yb = y.to_bits();
    let mut ea = ((xb >> 64) & 0x7fff) as u32;
    let mut eb = ((yb >> 64) & 0x7fff) as u32;
    let mut ma = xb as u64;
    let mut mb = yb as u64;
    // Canonical normal finite with headroom below overflow (eb <= 0x7ffd guarantees sqrt < 2^16384).
    if ea == 0 || eb == 0 || ea >= 0x7ffe || eb >= 0x7ffe || (ma >> 63) == 0 || (mb >> 63) == 0 {
        return None;
    }
    if (eb, mb) > (ea, ma) {
        core::mem::swap(&mut ea, &mut eb);
        core::mem::swap(&mut ma, &mut mb);
    }
    let d = ea - eb;
    if d >= 34 {
        // |b| < 2^-33 |a| => a^2 < a^2 + b^2 < (a + 0.5 ulp(a))^2 strictly.
        let (re, rm) = if mode == Rounding::Up {
            if ma == u64::MAX { (ea + 1, 1u64 << 63) } else { (ea, ma + 1) }
        } else {
            (ea, ma)
        };
        return Some((
            F::from_bits((u128::from(re) << 64) | u128::from(rm)),
            Status::flags(crate::status::Flags::INEXACT),
        ));
    }
    let pa = u128::from(ma) * u128::from(ma);
    let pb = u128::from(mb) * u128::from(mb);
    let s2 = 2 * d; // 0..=66
    let pb_hi = pb >> s2;
    let mut rem_b = if s2 == 0 { 0 } else { pb & ((1u128 << s2) - 1) };
    let (sum_lo, carry) = pa.overflowing_add(pb_hi);
    let (n, fb, mut res_e) = if carry {
        rem_b |= (sum_lo & 3) << s2;
        ((1u128 << 126) | (sum_lo >> 2), s2 + 2, ea + 1)
    } else {
        (sum_lo, s2, ea)
    };
    let (r, rem) = isqrt_u128_norm(n);
    if rem == 0 && rem_b == 0 {
        return Some((F::from_bits((u128::from(res_e) << 64) | u128::from(r)), Status::OK));
    }
    let up = match mode {
        Rounding::Nearest => match rem.cmp(&u128::from(r)) {
            core::cmp::Ordering::Greater => true,
            core::cmp::Ordering::Less => false,
            core::cmp::Ordering::Equal => {
                if fb == 0 {
                    false
                } else {
                    let quarter = 1u128 << (fb - 2);
                    match rem_b.cmp(&quarter) {
                        core::cmp::Ordering::Greater => true,
                        core::cmp::Ordering::Less => false,
                        core::cmp::Ordering::Equal => (r & 1) == 1,
                    }
                }
            }
        },
        Rounding::Up => true,
        Rounding::Down | Rounding::Zero => false,
    };
    let res_m = if up {
        if r == u64::MAX {
            res_e += 1;
            1u64 << 63
        } else {
            r + 1
        }
    } else {
        r
    };
    Some((
        F::from_bits((u128::from(res_e) << 64) | u128::from(res_m)),
        Status::flags(crate::status::Flags::INEXACT),
    ))
}

/// [`hypot`] by the exact sum of the exact squares (D-10.13), every format: the `double`
/// kernel's oracle in the tests.
#[doc(hidden)]
pub fn hypot_exact<F: Float>(x: F, y: F, mode: Rounding) -> (F, Status) {
    let (a, b) = (float::decode(x), float::decode(y));
    let inf = a.kind == Kind::Inf || b.kind == Kind::Inf;
    let signalling = [a.kind, b.kind].iter().any(|k| matches!(k, Kind::SNan | Kind::Invalid));
    if inf && !signalling {
        return (float::inf(false), Status::OK);
    }
    if let Some(r) = fused::nan_operands::<F, F>(&[a, b]) {
        return r;
    }
    let root = arith::hypot_exact::<F>(&a, &b);
    if root.sig == 0 {
        return (float::zero(false), Status::OK);
    }
    let (v, flags) = float::round::<F>(root, mode);
    (v, float::range_errno(v, Status::flags(flags)))
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    clippy::unreadable_literal
)]
mod tests {
    use super::*;
    use crate::float::F80;

    const MODES: [Rounding; 4] = [Rounding::Nearest, Rounding::Down, Rounding::Up, Rounding::Zero];

    fn f80_raw(neg: bool, sig: u64, top: i32) -> F80 {
        let s = sig | (1u64 << 63);
        let eb = (top + 16383) as u128;
        let sign = if neg { 1u128 << 79 } else { 0 };
        F80(sign | (eb << 64) | u128::from(s))
    }

    fn f80_of(v: f64) -> F80 {
        float::convert::<f64, F80>(v, Rounding::Nearest).0
    }

    /// Spec §10.3 (D-10.13): `hypotl` integer path matches `hypot_exact` bit-for-bit (value and
    /// `Status` flags) across all four rounding modes, exact Pythagorean triples, exact 65-bit
    /// midpoints, exponent carries, edge exponents, specials, and random normal inputs.
    #[test]
    fn f80_hypot_int_matches_exact_all_modes() {
        let mut pairs = std::vec![
            (f80_of(3.0), f80_of(4.0)),
            (f80_of(-3.0), f80_of(4.0)),
            (f80_of(5.0), f80_of(-12.0)),
            (f80_of(8.0), f80_of(15.0)),
            (f80_of(1.0), f80_of(1.0)),
            (f80_of(0.0), f80_of(0.0)),
            (f80_of(-0.0), f80_of(3.0)),
            (f80_of(f64::INFINITY), f80_of(f64::NAN)),
            (f80_of(f64::NEG_INFINITY), f80_of(1.0)),
            (f80_of(f64::NAN), f80_of(1.0)),
            (F80(1), F80(2)), // subnormals
            (F80(0x3fffu128 << 64), f80_of(1.0)), // invalid x87 unnormal
            (F80((0x7fffu128 << 64) | (1u128 << 63) | 1), f80_of(f64::INFINITY)), // sNaN + Inf
            (f80_raw(false, u64::MAX, 0), f80_raw(false, 1u64 << 63, -32)), // r == MAX round up
            (f80_raw(false, u64::MAX, 0), f80_raw(false, u64::MAX, -33)),
            (f80_raw(false, u64::MAX, 0), f80_raw(false, u64::MAX, -34)),
            (f80_raw(false, u64::MAX, 16382), f80_raw(false, u64::MAX, 16382)), // near overflow
            (f80_raw(false, u64::MAX, 16383), f80_raw(false, u64::MAX, 16383)), // overflow
            (f80_raw(false, 1u64 << 63, 16383), f80_raw(false, 1u64 << 63, 16350)),
            (f80_raw(false, 1u64 << 63, -16382), f80_raw(false, 1u64 << 63, -16382)), // min normal
        ];
        // Exact 65-bit midpoints (Pythagorean triples with odd 65-bit hypotenuse).
        for m in [3_037_000_501u128, 3_037_000_503, 4_000_000_001] {
            let n = 2_000_000_000u128;
            let a = (m * m - n * n) as u64;
            let b = (2 * m * n) as u64;
            let lza = a.leading_zeros() as i32;
            let lzb = b.leading_zeros() as i32;
            pairs.push((f80_raw(false, a << lza, -lza), f80_raw(false, b << lzb, -lzb)));
        }
        for (x, y) in pairs {
            for mode in MODES {
                assert_eq!(hypot(x, y, mode), hypot_exact(x, y, mode), "hypot({x:?}, {y:?}) {mode:?}");
                assert_eq!(hypot(y, x, mode), hypot_exact(y, x, mode), "hypot({y:?}, {x:?}) {mode:?}");
            }
        }
        // Exact 3-4-5 must raise no flags at all.
        let (v, st) = hypot(f80_of(3.0), f80_of(4.0), Rounding::Nearest);
        assert_eq!((v, st), (f80_of(5.0), Status::OK));

        // Random normal sweep across exponent differences 0..100 and full exponent range.
        let mut s = 0x517c_c1b7_2722_0a95u64;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        let diffs = [0, 0, 1, 2, 3, 5, 16, 31, 32, 33, 34, 35, 65, 100];
        let mut handled = 0usize;
        let mut total = 0usize;
        for _ in 0..1500 {
            let ea = -16380 + (next() % 32760) as i32; // -16380..=16379
            let d = diffs[(next() as usize) % diffs.len()];
            let eb = (ea - d).max(-16382);
            let x = f80_raw(next() & 1 != 0, next(), ea);
            let y = f80_raw(next() & 1 != 0, next(), eb);
            for mode in MODES {
                total += 1;
                if f80_hypot_int(x, y, mode).is_some() {
                    handled += 1;
                }
                assert_eq!(hypot(x, y, mode), hypot_exact(x, y, mode), "hypot({x:?}, {y:?}) {mode:?}");
            }
        }
        assert_eq!(handled, total, "all normal interior pairs must be handled by f80_hypot_int");
    }
}
