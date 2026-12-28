//! Shared 192-bit floating-point (`QVal`) arithmetic, 3-stage Clenshaw evaluation,
//! reduced sine/cosine, and Ziv rounding helpers for binary128 (`_Float128`) special functions.

use crate::coeffs::tables as t;
use crate::float::{self, Exact, Float};
use crate::mp::MpConst;
use crate::status::{Rounding, Status};
use crate::wide_int::arc::soft_sqrt;
use crate::wide_int::quad::explog::{
    QVal, ZERO, div_q, mul_q, normalize, round_exp_signed, sqrt_q,
};
use crate::wide_int::quad::{ONE, W3, mulhi3};
use crate::wide_int::{M64, mulhi};

use super::f128_tables::{ChebTable, INV_EVEN_FACT, INV_ODD_FACT, QConst, SQRT_HALF};

/// Sentinel zero `QVal` (`m.h == 0`).
pub(super) const Q_ZERO: QVal = QVal { neg: false, m: ZERO, e: i32::MIN / 2 };

/// Relative error margin for `B = 140` (`2^-140` relative).
pub(super) const ERR_140: u128 = (1u128 << (192 - 140)) + 16;
/// Relative error margin for `B = 145` (`2^-145` relative).
pub(super) const ERR_145: u128 = (1u128 << (192 - 145)) + 16;

/// Convert a generated 384-bit [`MpConst`] into a rounded 192-bit [`QVal`].
#[inline]
pub(super) const fn q_from_mp(c: &MpConst) -> QVal {
    let h = ((c.1[5] as u128) << 64) | (c.1[4] as u128);
    let l = c.1[3];
    let rb = c.1[2] >> 63;
    let (l2, c0) = l.overflowing_add(rb);
    let (h2, c1) = h.overflowing_add(c0 as u128);
    if c1 {
        QVal { neg: false, m: ONE, e: c.0 as i32 - 191 }
    } else {
        QVal { neg: false, m: W3 { h: h2, l: l2 }, e: c.0 as i32 - 192 }
    }
}

/// Convert a [`QConst`] table entry into a [`QVal`].
#[inline(always)]
pub(super) const fn q_from_const(c: QConst) -> QVal {
    QVal { neg: false, m: W3 { h: ((c.0 as u128) << 64) | (c.1 as u128), l: c.2 }, e: c.3 }
}

pub(super) const Q_PI: QVal = q_from_mp(&t::MP_PI);
pub(super) const Q_EULER: QVal = q_from_mp(&t::MP_EULER);
pub(super) const Q_LN_PI: QVal = q_from_mp(&t::MP_LN_PI);
pub(super) const Q_HALF_LN_2PI: QVal = q_from_mp(&t::MP_HALF_LN_2PI);
pub(super) const Q_TWO_OVER_SQRT_PI: QVal = q_from_mp(&t::MP_TWO_OVER_SQRT_PI);
pub(super) const Q_INV_SQRT_PI: QVal = q_from_mp(&t::MP_INV_SQRT_PI);
pub(super) const Q_TWO_OVER_PI: QVal = q_from_mp(&t::MP_TWO_OVER_PI);
pub(super) const Q_SQRT_HALF: QVal = q_from_const(SQRT_HALF);

#[inline(always)]
pub(super) fn q_is_zero(a: QVal) -> bool {
    a.m.h == 0
}

/// Floor of `log2 |a|` for a nonzero `a`.
#[inline(always)]
pub(super) fn q_top(a: QVal) -> i32 {
    a.e + 191
}

/// Exact `QVal` of an unsigned 64-bit integer.
#[inline]
pub(super) fn q_from_u64(v: u64) -> QVal {
    if v == 0 {
        return Q_ZERO;
    }
    let lz = v.leading_zeros();
    QVal { neg: false, m: W3 { h: u128::from(v) << (64 + lz), l: 0 }, e: -(128 + lz as i32) }
}

/// `QVal` approximated as `f64` via bit assembly (no float conversion instructions or flags).
#[inline]
pub(super) fn q_to_f64(q: QVal) -> f64 {
    if q.m.h == 0 {
        return 0.0;
    }
    let exp = q.e + 191;
    if exp < -1022 {
        return 0.0;
    }
    if exp > 1023 {
        return f64::from_bits((u64::from(q.neg) << 63) | (0x7ffu64 << 52));
    }
    let mant = ((q.m.h >> 75) as u64) & ((1u64 << 52) - 1);
    f64::from_bits((u64::from(q.neg) << 63) | (((exp + 1023) as u64) << 52) | mant)
}

/// Signed 192-bit addition `a + b` (exact when opposite-sign operands differ by `<= 1` binade).
#[inline]
pub(super) fn q_add(a: QVal, b: QVal) -> QVal {
    if q_is_zero(a) {
        return b;
    }
    if q_is_zero(b) {
        return a;
    }
    let (hi, lo) = if (a.e, a.m.h, a.m.l) >= (b.e, b.m.h, b.m.l) { (a, b) } else { (b, a) };
    let diff_e = i64::from(hi.e) - i64::from(lo.e);
    if diff_e >= 193 {
        return hi;
    }
    let d = diff_e as u32;
    if hi.neg == lo.neg {
        let lo_s = lo.m.shr(d);
        let (l, c0) = hi.m.l.overflowing_add(lo_s.l);
        let (h0, c1) = hi.m.h.overflowing_add(lo_s.h);
        let (h, c2) = h0.overflowing_add(u128::from(c0));
        return if c1 || c2 {
            let m = W3 { h: (1u128 << 127) | (h >> 1), l: ((h as u64) << 63) | (l >> 1) };
            QVal { neg: hi.neg, m, e: hi.e + 1 }
        } else {
            QVal { neg: hi.neg, m: W3 { h, l }, e: hi.e }
        };
    }
    if d == 0 {
        let diff = hi.m.sub(lo.m);
        if diff == ZERO {
            return Q_ZERO;
        }
        let (m, lz) = normalize(diff);
        return QVal { neg: hi.neg, m, e: hi.e - lz as i32 };
    }
    if d == 1 {
        let borrow = lo.m.l & 1;
        let mut diff = hi.m.sub(lo.m.shr(1));
        if borrow != 0 {
            diff = diff.sub(W3 { h: 0, l: 1 });
        }
        if diff.h >> 127 != 0 {
            return QVal { neg: hi.neg, m: diff, e: hi.e };
        }
        let shifted = W3 { h: (diff.h << 1) | u128::from(diff.l >> 63), l: (diff.l << 1) | borrow };
        if shifted == ZERO {
            return Q_ZERO;
        }
        let (m, lz) = normalize(shifted);
        return QVal { neg: hi.neg, m, e: hi.e - 1 - lz as i32 };
    }
    let diff = hi.m.sub(lo.m.shr(d));
    let lz = diff.h.leading_zeros();
    QVal { neg: hi.neg, m: diff.shl(lz), e: hi.e - lz as i32 }
}

/// Signed 192-bit negation `-a` (preserves zero).
#[inline(always)]
pub(super) fn q_neg(a: QVal) -> QVal {
    if q_is_zero(a) { Q_ZERO } else { a.signed(!a.neg) }
}

/// Signed 192-bit subtraction `a - b`.
#[inline(always)]
pub(super) fn q_sub(a: QVal, b: QVal) -> QVal {
    q_add(a, q_neg(b))
}

/// Signed 192-bit multiplication `a * b` (handles zero).
#[inline(always)]
pub(super) fn q_mul(a: QVal, b: QVal) -> QVal {
    if q_is_zero(a) || q_is_zero(b) { Q_ZERO } else { mul_q(a, b) }
}

/// Exact-top-192-bit multiplication `a * k` by an unsigned 64-bit integer (`< 2^-191` relative).
#[inline]
pub(super) fn q_mul_u64(a: QVal, k: u64) -> QVal {
    if q_is_zero(a) || k == 0 {
        return Q_ZERO;
    }
    let ku = u128::from(k);
    let p0 = u128::from(a.m.l) * ku;
    let p1 = (a.m.h & M64) * ku + (p0 >> 64);
    let p2 = (a.m.h >> 64) * ku + (p1 >> 64);
    let lz = p2.leading_zeros();
    let (h, l, e) = if lz == 0 {
        (p2, p1 as u64, a.e + 64)
    } else if lz < 64 {
        let h = (p2 << lz) | ((p1 & M64) >> (64 - lz));
        let l = ((p1 as u64) << lz) | ((p0 as u64) >> (64 - lz));
        (h, l, a.e + 64 - lz as i32)
    } else {
        ((p2 << 64) | (p1 & M64), p0 as u64, a.e)
    };
    QVal { neg: a.neg, m: W3 { h, l }, e }
}

/// Signed 192-bit division `a / b` (`< 2^-162.2` relative; returns `Q_ZERO` if `a` is zero).
#[inline(always)]
pub(super) fn q_div(a: QVal, b: QVal) -> QVal {
    if q_is_zero(a) { Q_ZERO } else { div_q(a, b) }
}

/// Reciprocal `1 / b` refined with one Newton step (`< 2^-186` relative).
#[inline]
pub(super) fn q_recip_refined(b: QVal) -> QVal {
    let r0 = div_q(QVal::ONE, b);
    mul_q(r0, q_sub(QVal::TWO, mul_q(b, r0)))
}

/// Square root `sqrt(|a|)` (`< 2^-186` relative).
#[inline(always)]
pub(super) fn q_sqrt(a: QVal) -> QVal {
    if q_is_zero(a) { Q_ZERO } else { sqrt_q(a, soft_sqrt) }
}

/// Round `v` into binary128 `F` given an upper bound `2^abs_err_exp` on `|v - true_val|`.
#[inline]
pub(super) fn round_q_abs<F: Float>(v: QVal, abs_err_exp: i32, mode: Rounding) -> Option<(F, Status)> {
    if q_is_zero(v) {
        return None;
    }
    let shift = i64::from(abs_err_exp) - i64::from(v.e);
    if shift >= 74 {
        return None;
    }
    let err = if shift <= 0 { 17u128 } else { (1u128 << (shift as u32)) + 16 };
    round_exp_signed::<F>(v.neg, v.m, v.e, mode, err)
}

/// Round `v` into binary128 `F` given an upper bound `abs_err` (`f64`, positive) on `|v - true|`.
#[inline]
pub(super) fn round_q_f64_err<F: Float>(v: QVal, abs_err: f64, mode: Rounding) -> Option<(F, Status)> {
    if q_is_zero(v) || !abs_err.is_finite() {
        return None;
    }
    if abs_err <= 0.0 {
        return round_exp_signed::<F>(v.neg, v.m, v.e, mode, ERR_140);
    }
    let eb = ((abs_err.to_bits() >> 52) & 0x7ff) as i32;
    let abs_err_exp = if eb == 0 { -1021 } else { eb - 1022 };
    round_q_abs::<F>(v, abs_err_exp, mode)
}

/// `2` moved slightly below in magnitude (`2 - delta`) for `erfc(x <= -9)`.
#[inline]
pub(super) fn f128_beside_two_below<F: Float>(mode: Rounding) -> (F, Status) {
    let (r, flags) = float::round::<F>(
        Exact { neg: false, sig: (1u128 << 127) - 1, exp: -126, sticky: true },
        mode,
    );
    (r, float::range_errno(r, Status::flags(flags)))
}

// ----------------------------------------------------------------------------- 3-stage Clenshaw

/// Signed 192-bit two's-complement fixed-point value `(h * 2^64 + l) * 2^-187`.
type S3 = (i128, u64);

#[inline(always)]
fn s3_add(a: S3, b: S3) -> S3 {
    let (l, c) = a.1.overflowing_add(b.1);
    (a.0.wrapping_add(b.0).wrapping_add(i128::from(c)), l)
}

#[inline(always)]
fn s3_sub(a: S3, b: S3) -> S3 {
    let (l, b0) = a.1.overflowing_sub(b.1);
    (a.0.wrapping_sub(b.0).wrapping_sub(i128::from(b0)), l)
}

#[inline(always)]
fn s3_from_tuple(c: (i64, u64, u64)) -> S3 {
    ((i128::from(c.0) << 64) | i128::from(c.1), c.2)
}

#[inline(always)]
fn s3_abs(a: S3) -> (bool, W3) {
    if a.0 < 0 {
        let (h, l) = s3_sub((0, 0), a);
        (true, W3 { h: h as u128, l })
    } else {
        (false, W3 { h: a.0 as u128, l: a.1 })
    }
}

#[inline(always)]
fn s3_mul_u(u_neg: bool, u_mag: W3, b: S3, sh: u32) -> S3 {
    let (b_neg, b_mag) = s3_abs(b);
    let p = mulhi3(u_mag, b_mag).shl(sh);
    let s = (p.h as i128, p.l);
    if u_neg ^ b_neg { s3_sub((0, 0), s) } else { s }
}

/// Convert a small `f64` (`|v| < 2^-50`) into `i128` in units `2^-176` via bit extraction.
#[inline]
fn f64_to_i128_q176(v: f64) -> i128 {
    let b = v.to_bits();
    let exp = ((b >> 52) & 0x7ff) as i32;
    if exp == 0 {
        return 0;
    }
    let sig = (b & ((1u64 << 52) - 1)) | (1u64 << 52);
    let sh = exp - 899;
    let mag = if sh >= 0 {
        if sh >= 74 {
            return 0;
        }
        u128::from(sig) << (sh as u32)
    } else if sh > -53 {
        u128::from(sig) >> ((-sh) as u32)
    } else {
        0
    };
    if b >> 63 != 0 { -(mag as i128) } else { mag as i128 }
}

/// Evaluate `sum c_k T_k(u)` on `u in [-1, 1]` using the 3-stage split table (`< 2^-160` abs).
pub(super) fn clenshaw_q(u: QVal, tab: &ChebTable) -> QVal {
    let (u_neg, u_mag) = if q_is_zero(u) {
        (false, ZERO)
    } else {
        let sh = -191 - u.e;
        if sh < 0 { (u.neg, ONE) } else { (u.neg, u.m.shr(sh as u32)) }
    };
    // Stage 1: f64 trailing terms (|b_k| < 2^-107).
    let u2_f = 2.0 * q_to_f64(u);
    let (mut b1_f, mut b2_f) = (0.0f64, 0.0f64);
    for &bits in tab.cf64.iter().rev() {
        let next = u2_f * b1_f - b2_f + f64::from_bits(bits);
        b2_f = b1_f;
        b1_f = next;
    }
    // Stage 2: i128 middle terms in units 2^-176 (|b_k| < 2^-52).
    let u_127 = u_mag.h;
    let (mut b1_i, mut b2_i) = (f64_to_i128_q176(b1_f), f64_to_i128_q176(b2_f));
    for &ck in tab.c128.iter().rev() {
        let p = (mulhi(u_127, b1_i.unsigned_abs()) << 2) as i128;
        let prod = if u_neg ^ (b1_i < 0) { -p } else { p };
        let next = prod.wrapping_sub(b2_i).wrapping_add(ck);
        b2_i = b1_i;
        b1_i = next;
    }
    // Stage 3: S3 leading terms in units 2^-187.
    let mut b1: S3 = (b1_i >> 53, (b1_i as u64) << 11);
    let mut b2: S3 = (b2_i >> 53, (b2_i as u64) << 11);
    for &ck in tab.c192.iter().skip(1).rev() {
        let prod = s3_mul_u(u_neg, u_mag, b1, 2);
        let next = s3_add(s3_sub(prod, b2), s3_from_tuple(ck));
        b2 = b1;
        b1 = next;
    }
    let res = s3_add(s3_sub(s3_mul_u(u_neg, u_mag, b1, 1), b2), s3_from_tuple(tab.c192[0]));
    let (neg, mag) = s3_abs(res);
    if mag == ZERO {
        return Q_ZERO;
    }
    let (m, lz) = normalize(mag);
    QVal { neg, m, e: -187 - lz as i32 }
}

// ----------------------------------------------------------------------------- reduced sin/cos

/// `sin(theta)` for `0 < theta <= pi/4`, accurate to `< 2^-165` relative.
pub(super) fn sin_reduced_q(theta: QVal) -> QVal {
    let u = mul_q(theta, theta).signed(true);
    let mut acc = q_from_const(INV_ODD_FACT[19]);
    for &c in INV_ODD_FACT[..19].iter().rev() {
        acc = q_add(q_from_const(c), mul_q(u, acc));
    }
    mul_q(theta, q_add(QVal::ONE, mul_q(u, acc)))
}

/// `cos(theta)` for `0 < theta <= pi/4`, accurate to `< 2^-165` relative.
pub(super) fn cos_reduced_q(theta: QVal) -> QVal {
    let u = mul_q(theta, theta).signed(true);
    let mut acc = q_from_const(INV_EVEN_FACT[19]);
    for &c in INV_EVEN_FACT[..19].iter().rev() {
        acc = q_add(q_from_const(c), mul_q(u, acc));
    }
    q_add(QVal::ONE, mul_q(u, acc))
}
