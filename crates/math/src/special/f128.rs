//! 192-bit fixed-point first tier for binary128 (`_Float128`, 113-bit significand) `erf`,
//! `erfc`, `lgamma`, and `tgamma` (spec §10.3).
//!
//! Each kernel evaluates the function in 192-bit [`QVal`] arithmetic with a proved conservative
//! error bound and applies Ziv's integer rounding test. Whenever the operand is special (NaN,
//! infinity, zero, pole/exact integer, or near a sensitive root/boundary) or the rounding test
//! declines, `None` returns control to the 384-bit accurate path unchanged.

use crate::coeffs::tables as t;
use crate::elem;
use crate::float::{self, Float, Kind, Num};
use crate::status::{Rounding, Status};
use crate::wide::{self, near_one};
use crate::wide_int::quad::explog::{
    QVal, div_q, exp_q_wide, ln1p_q, ln_w3, mul_q, round_exp_signed, unpack_f128,
};
use crate::wide_int::quad::{W3, round_within};

use super::f128_q::{
    ERR_140, ERR_145, Q_EULER, Q_HALF_LN_2PI, Q_INV_SQRT_PI, Q_LN_PI, Q_PI, Q_TWO_OVER_SQRT_PI,
    Q_ZERO, clenshaw_q, cos_reduced_q, f128_beside_two_below, q_add, q_from_mp, q_from_u64,
    q_is_zero, q_sub, q_to_f64, q_top, round_q_abs, sin_reduced_q,
};
use super::f128_tables as ft;

/// `erf(ax)` for `2^-75 <= ax < 2.0`, within `2^-158` relative.
#[inline]
fn erf_pos_lt2(ax: QVal) -> QVal {
    let z = mul_q(ax, ax);
    let u = q_sub(z.ldexp(-1), QVal::ONE);
    mul_q(ax, clenshaw_q(u, &ft::ERF_0_2))
}

/// `erfc(ax)` for `2.0 <= ax < 107.0`, within `2^-148` relative.
fn erfc_pos_ge2(ax: QVal) -> Option<QVal> {
    let z = mul_q(ax, ax).signed(true);
    let ev = exp_q_wide(z)?;
    let t = div_q(QVal::ONE, ax);
    let top = q_top(ax);
    let erfcx = if top < 4 {
        let tab = match top {
            1 => &ft::ERFCX_2_4,
            2 => &ft::ERFCX_4_8,
            _ => &ft::ERFCX_8_16,
        };
        let u = q_sub(t.ldexp(top + 2), q_from_u64(3));
        mul_q(clenshaw_q(u, tab), t)
    } else {
        let w = mul_q(t, t);
        let u = q_sub(w.ldexp(9), QVal::ONE);
        mul_q(mul_q(clenshaw_q(u, &ft::ERFCX_16_INF), t), Q_INV_SQRT_PI)
    };
    Some(mul_q(ev, erfcx))
}

/// `erff128(x)` in 192-bit arithmetic with Ziv rounding test (`F` is binary128).
pub(super) fn f128_erf<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    let n = float::decode(x);
    if n.kind != Kind::Finite {
        return None;
    }
    let top = n.top();
    if top < -75 {
        let (m, e) = unpack_f128(&n)?;
        let v = mul_q(QVal::from_norm(n.neg, m, e), Q_TWO_OVER_SQRT_PI);
        return round_exp_signed::<F>(n.neg, v.m, v.e, mode, ERR_140);
    }
    if top >= 4 {
        return Some(near_one(n.neg, false, mode));
    }
    let (m, e) = unpack_f128(&n)?;
    if top == 3 && m >= (9u128 << 109) {
        return Some(near_one(n.neg, false, mode));
    }
    let ax = QVal::from_norm(false, m, e);
    if top < 1 {
        let v = erf_pos_lt2(ax).signed(n.neg);
        return round_within::<F>(v.neg, v.m, v.e, mode, ERR_145);
    }
    let ec = erfc_pos_ge2(ax)?;
    let v = q_sub(QVal::ONE, ec).signed(n.neg);
    round_within::<F>(v.neg, v.m, v.e, mode, ERR_145)
}

/// `erfcf128(x)` in 192-bit arithmetic with Ziv rounding test (`F` is binary128).
pub(super) fn f128_erfc<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    let n = float::decode(x);
    if n.kind != Kind::Finite {
        return None;
    }
    let top = n.top();
    if top < -149 {
        return Some(near_one(false, n.neg, mode));
    }
    let (m, e) = unpack_f128(&n)?;
    let ax = QVal::from_norm(false, m, e);
    if n.neg {
        if top >= 4 || (top == 3 && m >= (9u128 << 109)) {
            return Some(f128_beside_two_below::<F>(mode));
        }
        if top < 1 {
            let ev = if top < -75 { mul_q(ax, Q_TWO_OVER_SQRT_PI) } else { erf_pos_lt2(ax) };
            let v = q_add(QVal::ONE, ev);
            return round_within::<F>(false, v.m, v.e, mode, ERR_140);
        }
        let ec = erfc_pos_ge2(ax)?;
        let v = q_sub(QVal::TWO, ec);
        return round_within::<F>(false, v.m, v.e, mode, ERR_145);
    }
    if top < 1 {
        let ev = if top < -75 { mul_q(ax, Q_TWO_OVER_SQRT_PI) } else { erf_pos_lt2(ax) };
        let v = q_sub(QVal::ONE, ev);
        return round_within::<F>(false, v.m, v.e, mode, ERR_140);
    }
    if top >= 7 || (top == 6 && m >= (107u128 << 106)) {
        return Some(elem::underflow(false, mode));
    }
    let v = erfc_pos_ge2(ax)?;
    round_exp_signed::<F>(false, v.m, v.e, mode, ERR_140)
}

// ----------------------------------------------------------------------------- lgamma / tgamma

/// Stirling's series `ln Gamma(y)` for `y >= 24.0`, returning `(value, abs_err_exp)`.
fn stirling_q(y: QVal) -> Option<(QVal, i32)> {
    let ln_y = ln_w3(y.m, y.e)?;
    let half = QVal::ONE.ldexp(-1);
    let lead = q_sub(mul_q(q_sub(y, half), ln_y), y);
    let mut s = q_add(lead, Q_HALF_LN_2PI);
    let inv = div_q(QVal::ONE, y);
    let inv2 = mul_q(inv, inv);
    let mut p = inv;
    for (k, ck) in t::MP_STIRLING[..28].iter().enumerate() {
        let term = mul_q(q_from_mp(ck), p);
        s = if k & 1 == 0 { q_add(s, term) } else { q_sub(s, term) };
        if q_top(term) < q_top(s) - 165 {
            break;
        }
        p = mul_q(p, inv2);
    }
    let lead_top = (q_top(y) + q_top(ln_y) + 2).max(1);
    Some((s, lead_top - 142))
}

/// `ln(1 + t)` for signed `0 < |t| <= 0.25`, within `2^-145.8` relative.
#[inline]
fn ln1p_signed_q(t: QVal) -> Option<QVal> {
    if q_top(t) <= -14 {
        return ln1p_q(t);
    }
    let u = q_add(QVal::ONE, t);
    ln_w3(u.m, u.e)
}

/// `ln Gamma(1 + t)` for `0 < |t| <= 0.25` via `t * Q2(t) - ln(1 + t)`.
fn lgamma_near_one_q(t: QVal) -> Option<(QVal, i32)> {
    let q = clenshaw_q(t.ldexp(2), &ft::LG2_Q);
    let ln1pt = ln1p_signed_q(t)?;
    let res = q_sub(mul_q(t, q), ln1pt);
    Some((res, q_top(t) - 142))
}

/// True when `|x| <= 0.25`.
#[inline]
fn le_quarter(t: QVal) -> bool {
    q_is_zero(t) || q_top(t) < -2 || (q_top(t) == -2 && t.m.h == (1u128 << 127) && t.m.l == 0)
}

/// `ln Gamma(x)` for `0.25 <= x < 2^190`, returning `(value, abs_err_exp)`.
fn lgamma_pos_q(x: QVal) -> Option<(QVal, i32)> {
    let top = q_top(x);
    if top >= 5 || (top == 4 && x.m.h >= (24u128 << 123)) {
        return stirling_q(x);
    }
    let t2 = q_sub(x, QVal::TWO);
    if !q_is_zero(t2) && le_quarter(t2) {
        let res = mul_q(t2, clenshaw_q(t2.ldexp(2), &ft::LG2_Q));
        return Some((res, q_top(res) - 150));
    }
    let t1 = q_sub(x, QVal::ONE);
    if !q_is_zero(t1) && le_quarter(t1) {
        return lgamma_near_one_q(t1);
    }
    // RANGE: x in [0.25, 24.0) here.
    let k = (24 - (q_to_f64(x) as i32)).max(1) as u64;
    let mut prod = x;
    for j in 1..k {
        prod = mul_q(prod, q_add(x, q_from_u64(j)));
    }
    let (st, st_err) = stirling_q(q_add(x, q_from_u64(k)))?;
    let ln_p = ln_w3(prod.m, prod.e)?;
    let res = q_sub(st, ln_p);
    let err = st_err.max(q_top(st).max(q_top(ln_p)).max(1) - 142);
    Some((res, err))
}

/// Exact `|sin(pi * x)|`, `is_half` (exact `|sin| = 1`), and `signgam` for negative non-integer
/// `x <= -0.25`.
fn reflect_sin_pi(n: &Num) -> Option<(QVal, bool, i32)> {
    if n.exp >= 0 || n.exp < -114 {
        return None;
    }
    let sh = (-n.exp) as u32;
    let ip = n.sig >> sh;
    let mask = (1u128 << sh) - 1;
    let frac = n.sig & mask;
    if frac == 0 {
        return None;
    }
    let half = 1u128 << (sh - 1);
    let (m_odd, f_bits, f_neg) = if frac > half {
        (((ip + 1) & 1) != 0, (1u128 << sh) - frac, false)
    } else {
        ((ip & 1) != 0, frac, true)
    };
    let sign = if m_odd ^ f_neg { -1 } else { 1 };
    if f_bits == half {
        return Some((QVal::ONE, true, sign));
    }
    let quarter = half >> 1;
    let s = if f_bits <= quarter {
        let lz = f_bits.leading_zeros();
        let af = QVal { neg: false, m: W3 { h: f_bits << lz, l: 0 }, e: n.exp - 64 - lz as i32 };
        sin_reduced_q(mul_q(af, Q_PI))
    } else {
        let g_bits = half - f_bits;
        let lz = g_bits.leading_zeros();
        let g = QVal { neg: false, m: W3 { h: g_bits << lz, l: 0 }, e: n.exp - 64 - lz as i32 };
        cos_reduced_q(mul_q(g, Q_PI))
    };
    Some((s, false, sign))
}

/// `lgammaf128(x)` and `signgam` for positive finite `n`.
fn lgamma_pos_entry<F: Float>(n: &Num, mode: Rounding) -> Option<((F, Status), i32)> {
    let top = n.top();
    if (top == 0 || top == 1) && n.sig.is_power_of_two() {
        return None;
    }
    if top >= 16371 {
        return Some((elem::overflow(false, mode), 1));
    }
    if top >= 16369 {
        return None;
    }
    let (m, e) = unpack_f128(n)?;
    let ax = QVal::from_norm(false, m, e);
    if top >= 190 {
        let ln_x = ln_w3(ax.m, ax.e)?;
        let res = mul_q(ax, q_sub(ln_x, QVal::ONE));
        return round_exp_signed::<F>(false, res.m, res.e, mode, ERR_140).map(|r| (r, 1));
    }
    if top < -2 {
        let ln_x = ln_w3(ax.m, ax.e)?;
        let res = if top < -195 {
            ln_x.signed(false)
        } else if top < -75 {
            q_sub(ln_x.signed(false), mul_q(Q_EULER, ax))
        } else {
            let (lg1px, _) = lgamma_near_one_q(ax)?;
            q_sub(lg1px, ln_x)
        };
        return round_within::<F>(false, res.m, res.e, mode, ERR_140).map(|r| (r, 1));
    }
    let (res, err_exp) = lgamma_pos_q(ax)?;
    round_q_abs::<F>(res, err_exp, mode).map(|r| (r, 1))
}

/// `lgammaf128(x)` and `signgam` in 192-bit arithmetic with Ziv rounding test (`F` is binary128).
pub(super) fn f128_lgamma<F: Float>(x: F, mode: Rounding) -> Option<((F, Status), i32)> {
    let n = float::decode(x);
    if n.kind != Kind::Finite {
        return None;
    }
    if !n.neg {
        return lgamma_pos_entry(&n, mode);
    }
    if wide::integer(&n).0 {
        return None;
    }
    let top = n.top();
    let (m, e) = unpack_f128(&n)?;
    let ax = QVal::from_norm(false, m, e);
    if top < -2 {
        let ln_ax = ln_w3(ax.m, ax.e)?;
        let res = if top < -195 {
            ln_ax.signed(false)
        } else if top < -75 {
            q_add(ln_ax.signed(false), mul_q(Q_EULER, ax))
        } else {
            let (lg1px, _) = lgamma_near_one_q(ax.signed(true))?;
            q_sub(lg1px, ln_ax)
        };
        return round_within::<F>(false, res.m, res.e, mode, ERR_140).map(|r| (r, -1));
    }
    let (sin_f, is_half, sign) = reflect_sin_pi(&n)?;
    let ln_sin = if is_half { Q_ZERO } else { ln_w3(sin_f.m, sin_f.e)? };
    let (lg1mx, err1mx) = lgamma_pos_q(q_add(QVal::ONE, ax))?;
    let res = q_sub(q_sub(Q_LN_PI, ln_sin), lg1mx);
    let ln_top = if is_half { 0 } else { q_top(ln_sin) };
    let err_exp = err1mx.max(ln_top.max(q_top(lg1mx)).max(2) - 142);
    round_q_abs::<F>(res, err_exp, mode).map(|r| (r, sign))
}

/// Convert an absolute error exponent `err_lg` on `lg` into a Ziv margin on `exp(lg)` (`None`
/// if the margin would leave too few guard bits).
#[inline]
fn exp_rel_margin(err_lg: i32) -> Option<u128> {
    let sh = 192 + err_lg + 1;
    if sh >= 74 {
        return None;
    }
    let e_lg = if sh <= 0 { 0u128 } else { 1u128 << (sh as u32) };
    Some(e_lg + (1u128 << 44) + 16)
}

/// `tgammaf128(x)` for negative non-integer `x <= -0.25`.
fn tgamma_neg_reflect<F: Float>(n: &Num, ax: QVal, mode: Rounding) -> Option<(F, Status)> {
    let (sin_f, is_half, sign) = reflect_sin_pi(n)?;
    let neg = sign < 0;
    let top = n.top();
    if top >= 11 || (top == 10 && n.sig >= (1780u128 << 102)) {
        return Some(elem::underflow(neg, mode));
    }
    let one_minus_x = q_add(QVal::ONE, ax);
    if q_top(one_minus_x) < 5 && (q_top(one_minus_x) < 4 || one_minus_x.m.h < (24u128 << 123)) {
        // Shift 1 - x into [24, 25): Gamma(x) = sign * (pi * prod / |sin|) * exp(-stirling(y)).
        // RANGE: one_minus_x in (1.25, 24.0) here.
        let k = (24 - (q_to_f64(one_minus_x) as i32)).max(1) as u64;
        let mut prod = one_minus_x;
        for j in 1..k {
            prod = mul_q(prod, q_add(one_minus_x, q_from_u64(j)));
        }
        let (lg_y, err_lg) = stirling_q(q_add(one_minus_x, q_from_u64(k)))?;
        let ev = exp_q_wide(lg_y.signed(true))?;
        let num = mul_q(mul_q(Q_PI, prod), ev);
        let r = if is_half { num } else { div_q(num, sin_f) };
        let err = exp_rel_margin(err_lg)?;
        return round_exp_signed::<F>(neg, r.m, r.e, mode, err);
    }
    let (lg1mx, err1mx) = stirling_q(one_minus_x)?;
    let ln_sin = if is_half { Q_ZERO } else { ln_w3(sin_f.m, sin_f.e)? };
    let lg = q_sub(q_sub(Q_LN_PI, ln_sin), lg1mx);
    let lg_f = q_to_f64(lg);
    if lg_f > 11_365.0 {
        return Some(elem::overflow(neg, mode));
    }
    if lg_f < -11_445.0 {
        return Some(elem::underflow(neg, mode));
    }
    let ev = exp_q_wide(lg)?;
    let ln_top = if is_half { 0 } else { q_top(ln_sin) };
    let err_lg = err1mx.max(ln_top.max(q_top(lg1mx)).max(2) - 142);
    let err = exp_rel_margin(err_lg)?;
    round_exp_signed::<F>(neg, ev.m, ev.e, mode, err)
}

/// `tgammaf128(x)` in 192-bit arithmetic with Ziv rounding test (`F` is binary128).
pub(super) fn f128_tgamma<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    let n = float::decode(x);
    if n.kind != Kind::Finite || wide::integer(&n).0 {
        return None;
    }
    let top = n.top();
    let (m, e) = unpack_f128(&n)?;
    if top < -75 {
        if top <= -16382 || (n.sig.is_power_of_two() && top < -115) {
            return None;
        }
        let inv = div_q(QVal::ONE, QVal::from_norm(n.neg, m, e));
        let v = q_sub(inv, Q_EULER);
        return round_exp_signed::<F>(v.neg, v.m, v.e, mode, ERR_140);
    }
    let ax = QVal::from_norm(false, m, e);
    if !n.neg {
        if top >= 11 || (top == 10 && m >= (1756u128 << 102)) {
            return Some(elem::overflow(false, mode));
        }
        if top == 10 && m >= (1755u128 << 102) {
            return None;
        }
        if top < 4 || (top == 4 && m < (24u128 << 108)) {
            // RANGE: ax in [2^-75, 24.0) here.
            let k = (24 - (q_to_f64(ax) as i32)).max(1) as u64;
            let mut prod = ax;
            for j in 1..k {
                prod = mul_q(prod, q_add(ax, q_from_u64(j)));
            }
            let (lg_y, err_lg) = stirling_q(q_add(ax, q_from_u64(k)))?;
            let ev = exp_q_wide(lg_y)?;
            let r = div_q(ev, prod);
            let err = exp_rel_margin(err_lg)?;
            return round_exp_signed::<F>(false, r.m, r.e, mode, err);
        }
        let (lg, err_lg) = stirling_q(ax)?;
        let ev = exp_q_wide(lg)?;
        let err = exp_rel_margin(err_lg)?;
        return round_exp_signed::<F>(false, ev.m, ev.e, mode, err);
    }
    if top < -2 {
        // -0.25 < x <= -2^-75: Gamma(x) = exp(ln Gamma(1 + x)) / x.
        let xd = ax.signed(true);
        let (lg1px, err1) = lgamma_near_one_q(xd)?;
        let ev = exp_q_wide(lg1px)?;
        let r = div_q(ev, xd);
        let err = exp_rel_margin(err1)?;
        return round_exp_signed::<F>(true, r.m, r.e, mode, err);
    }
    tgamma_neg_reflect(&n, ax, mode)
}

#[cfg(test)]
mod tests {
    // Spec clause: §10.3 (_Float128 erf/erfc/lgamma/tgamma correctly rounded in all four modes).
    use super::*;
    use crate::float::F128;
    use crate::special;

    const MODES: [Rounding; 4] = [Rounding::Nearest, Rounding::Down, Rounding::Up, Rounding::Zero];

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn r128(&mut self) -> u128 {
            (u128::from(self.next()) << 64) | u128::from(self.next())
        }
    }

    fn f128(v: f64) -> F128 {
        float::convert::<f64, F128>(v, Rounding::Nearest).0
    }

    fn f128_raw(neg: bool, sig: u128, top: i32) -> F128 {
        let be = (top + 16383) as u128;
        F128((u128::from(neg) << 127) | (be << 112) | (sig & ((1u128 << 112) - 1)))
    }

    /// Spec §10.3: `erff128` 192-bit fast path matches `erf_accurate` bit-for-bit across all four
    /// rounding modes, edge values, subnormals, and dense random grids.
    #[test]
    fn f128_erf_matches_accurate_all_modes() {
        let edges = [
            0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN,
            1e-300, -1e-300, 1e-25, -1e-25, 1e-5, 0.5, 1.0, 1.5, 1.999999999999,
            2.0, 2.000000000001, 2.5, 3.0, 4.0, 5.0, 7.0, 8.9999, 9.0, 9.0001, 12.0, 100.0, -9.0,
        ];
        for &v in &edges {
            let x = f128(v);
            for mode in MODES {
                assert_eq!(special::erf(x, mode), special::erf_accurate(x, mode), "erf({v}) {mode:?}");
            }
        }
        let special_f128 = [
            F128(1),
            F128((1u128 << 127) | 1),
            f128_raw(false, 0, -16380),
            f128_raw(false, u128::MAX, 0),
            f128_raw(true, u128::MAX, 0),
            f128_raw(false, 0, 16383),
            f128_raw(true, 0, 16383),
        ];
        for x in special_f128 {
            for mode in MODES {
                assert_eq!(special::erf(x, mode), special::erf_accurate(x, mode), "erf({x:?}) {mode:?}");
            }
        }
        let mut g = Rng(0x1234_5678_9abc_def1);
        let (mut decided, mut total) = (0usize, 0usize);
        for _ in 0..400 {
            let neg = g.next() & 1 != 0;
            let top = [-90, -76, -75, -10, -2, -1, 0, 1, 2, 3, 4][(g.next() as usize) % 11];
            let x = f128_raw(neg, g.r128(), top);
            for mode in MODES {
                total += 1;
                if f128_erf(x, mode).is_some() {
                    decided += 1;
                }
                assert_eq!(special::erf(x, mode), special::erf_accurate(x, mode), "erf({x:?}) {mode:?}");
            }
        }
        assert!(decided * 100 >= total * 99, "erff128 decided {decided}/{total}");
    }

    /// Spec §10.3: `erfcf128` 192-bit fast path matches `erfc_accurate` bit-for-bit across all
    /// four rounding modes, edge values, underflow/subnormal boundaries, and random grids.
    #[test]
    fn f128_erfc_matches_accurate_all_modes() {
        let edges = [
            0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN,
            1e-300, -1e-300, 1e-25, -1e-25, 0.5, -0.5, 1.0, 1.999999999, 2.0, 2.000000001,
            3.9999, 4.0, 7.9999, 8.0, -9.0, 9.0, 15.999, 16.0, 16.001,
            25.0, 50.0, 100.0, 106.5, 106.7, 106.88, 106.905, 106.92, 107.0, 200.0, -200.0,
        ];
        for &v in &edges {
            let x = f128(v);
            for mode in MODES {
                assert_eq!(special::erfc(x, mode), special::erfc_accurate(x, mode), "erfc({v}) {mode:?}");
            }
        }
        let special_f128 = [
            F128(1),
            f128_raw(false, u128::MAX, 0),
            f128_raw(false, 1, 1),
            f128_raw(true, u128::MAX, 2),
            f128_raw(false, 0, -150),
            f128_raw(true, 0, -150),
            f128_raw(false, 0, 16383),
        ];
        for x in special_f128 {
            for mode in MODES {
                assert_eq!(special::erfc(x, mode), special::erfc_accurate(x, mode), "erfc({x:?}) {mode:?}");
            }
        }
        let mut g = Rng(0x9876_5432_1fed_cba3);
        let (mut decided, mut total) = (0usize, 0usize);
        for _ in 0..400 {
            let neg = g.next() & 3 == 0;
            let top = if neg {
                [-160, -80, -2, -1, 0, 1, 2, 3, 4][(g.next() as usize) % 9]
            } else {
                [-160, -80, -1, 0, 1, 2, 3, 4, 5, 6][(g.next() as usize) % 10]
            };
            let x = f128_raw(neg, g.r128(), top);
            for mode in MODES {
                total += 1;
                if f128_erfc(x, mode).is_some() {
                    decided += 1;
                }
                assert_eq!(special::erfc(x, mode), special::erfc_accurate(x, mode), "erfc({x:?}) {mode:?}");
            }
        }
        assert!(decided * 100 >= total * 95, "erfcf128 decided {decided}/{total}");
    }

    /// Spec §10.3: `lgammaf128` and `tgammaf128` 192-bit fast paths match `*_accurate` bit-for-bit
    /// (value, status, and `signgam`) across all four rounding modes, poles, roots, and extremes.
    #[test]
    fn f128_gamma_matches_accurate_all_modes() {
        let edges = [
            0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN,
            1e-300, -1e-300, 1e-25, -1e-25, 0.1, -0.1, 0.25, -0.25, 0.5, -0.5,
            0.75, -0.75, 0.999999, 1.0, 1.000001, 1.25, 1.4616321449683622, 1.5, -1.5,
            1.75, 1.999999, 2.0, 2.000001, 2.25, 2.5, -2.5, 3.0, -3.0, 3.5, -3.5,
            -3.04, -3.98, 10.5, -10.5, 23.9, 24.0, 24.1, 30.0, 50.5, 100.25,
            -24.25, -50.75, -100.125, -1750.5, -1785.5, 1750.5, 1755.5, 1756.0, 2000.0, 1e200,
        ];
        for &v in &edges {
            let x = f128(v);
            for mode in MODES {
                assert_eq!(special::lgamma(x, mode), special::lgamma_accurate(x, mode), "lgamma({v}) {mode:?}");
                assert_eq!(special::tgamma(x, mode), special::tgamma_accurate(x, mode), "tgamma({v}) {mode:?}");
            }
        }
        let special_f128 = [
            F128(1),
            F128((1u128 << 127) | 1),
            f128_raw(false, 1, 0),
            f128_raw(false, u128::MAX, -1),
            f128_raw(false, 1, 1),
            f128_raw(false, u128::MAX, 0),
            f128_raw(true, 1, 0),
            f128_raw(true, u128::MAX, -1),
            f128_raw(false, 0, -200),
            f128_raw(true, 0, -200),
            f128_raw(false, 12345, -200),
            f128_raw(false, 777, 1000),
            f128_raw(false, 777, 16360),
            f128_raw(false, 777, 16375),
        ];
        for x in special_f128 {
            for mode in MODES {
                assert_eq!(special::lgamma(x, mode), special::lgamma_accurate(x, mode), "lgamma({x:?}) {mode:?}");
                assert_eq!(special::tgamma(x, mode), special::tgamma_accurate(x, mode), "tgamma({x:?}) {mode:?}");
            }
        }
        let mut g = Rng(0xfeed_face_cafe_beef);
        let (mut lg_dec, mut tg_dec, mut total) = (0usize, 0usize, 0usize);
        for _ in 0..300 {
            let neg = g.next() & 3 == 0;
            let top = if neg {
                [-90, -10, -3, -2, -1, 0, 1, 2, 3, 5, 8][(g.next() as usize) % 11]
            } else {
                [-90, -10, -3, -2, -1, 0, 1, 2, 3, 4, 6, 9, 10][(g.next() as usize) % 13]
            };
            let x = f128_raw(neg, g.r128() | 1, top);
            for mode in MODES {
                total += 1;
                if f128_lgamma(x, mode).is_some() {
                    lg_dec += 1;
                }
                if f128_tgamma(x, mode).is_some() {
                    tg_dec += 1;
                }
                assert_eq!(special::lgamma(x, mode), special::lgamma_accurate(x, mode), "lgamma({x:?}) {mode:?}");
                assert_eq!(special::tgamma(x, mode), special::tgamma_accurate(x, mode), "tgamma({x:?}) {mode:?}");
            }
        }
        assert!(lg_dec * 100 >= total * 95, "lgammaf128 decided {lg_dec}/{total}");
        assert!(tg_dec * 100 >= total * 90, "tgammaf128 decided {tg_dec}/{total}");
    }
}
