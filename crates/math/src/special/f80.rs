//! Double-double first tier for x87 `long double` (`F80`, 64-bit significand) `erf`, `erfc`,
//! `lgamma`, and `tgamma` (spec §10.3, D-10.13).
//!
//! Each kernel evaluates the function in double-double arithmetic (~106 bits) with a conservative
//! error bound and applies Ziv's rounding test ([`crate::wide_dd::decide`] /
//! [`crate::wide_dd::decide_abs`]). Whenever the operand is special (NaN, infinity, zero,
//! pole/exact integer, overflow/underflow boundary) or the rounding test declines, `None` is
//! returned so the caller falls back to the 384-bit accurate path unchanged.

#![allow(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    clippy::unreadable_literal
)]

use crate::coeffs::tables as t;
use crate::dd::{self, Dd};
use crate::elem;
use crate::exp_log;
use crate::float::{self, Exact, Float, Kind, Num};
use crate::status::{Rounding, Status};
use crate::wide::{self, near_one};
use crate::wide_dd;

use super::f80_tables as ft;

/// Conservative error constants in `f64`: `2^-94`, `2^-96`, `2^-97`, `2^-98`.
const E94: f64 = f64::from_bits(0x3a10_0000_0000_0000);
const E96: f64 = f64::from_bits(0x39f0_0000_0000_0000);
const E97: f64 = f64::from_bits(0x39e0_0000_0000_0000);
const E98: f64 = f64::from_bits(0x39d0_0000_0000_0000);

/// Evaluate `sum_{k=0}^{n-1} c_k T_k(u)` on `u in [-1, 1]` by Clenshaw's recurrence:
/// trailing coefficients `c_f64` in `f64`, leading coefficients `c_dd` in double-double.
#[inline]
pub(super) fn clenshaw(u: Dd, c_dd: &[[u64; 2]], c_f64: &[u64]) -> Dd {
    let u2_f = 2.0 * u.hi;
    let mut b1_f = 0.0f64;
    let mut b2_f = 0.0f64;
    for &bits in c_f64.iter().rev() {
        let next = u2_f * b1_f - b2_f + f64::from_bits(bits);
        b2_f = b1_f;
        b1_f = next;
    }
    let u2 = u.scale(2.0);
    let mut b1 = Dd::from(b1_f);
    let mut b2 = Dd::from(b2_f);
    for &bits in c_dd.iter().skip(1).rev() {
        let next = u2.mul(b1).sub(b2).add(Dd::of(bits));
        b2 = b1;
        b1 = next;
    }
    u.mul(b1).sub(b2).add(Dd::of(c_dd[0]))
}

/// `sin(theta)` for `|theta| <= pi/4`, accurate to `< 2^-104` relative.
// TIER(special::lgamma_accurate): x87 double-double reflection sine; cbench_libm lgammal
#[inline]
fn sin_small_dd(theta: Dd) -> Dd {
    let u = theta.sqr().neg();
    theta.mul(dd::horner(u, &t::INV_ODD_FACT[..15], 9))
}

/// `cos(theta)` for `|theta| <= pi/4`, accurate to `< 2^-104` absolute.
// TIER(special::lgamma_accurate): x87 double-double reflection cosine; cbench_libm lgammal
#[inline]
fn cos_small_dd(theta: Dd) -> Dd {
    let u = theta.sqr().neg();
    dd::horner(u, &t::INV_EVEN_FACT[..15], 9)
}

/// Word `i` of `2/pi` behind two zero words (bit `j` of `2/pi` at bit `j + 127`).
#[inline]
fn two_over_pi_word(i: usize) -> u64 {
    match i.checked_sub(2) {
        Some(k) => t::TWO_OVER_PI.get(k).copied().unwrap_or(0),
        None => 0,
    }
}

/// `(sin |x|, cos |x|)` for a finite nonzero x87 operand `n` (`|x| >= 2^-34`), within `2^-99`
/// absolute across the full x87 exponent range (`|x| < 2^16384`).
pub(super) fn sin_cos_f80_dd(n: &Num) -> Option<(Dd, Dd)> {
    const M64: u128 = (1 << 64) - 1;
    let sig = u64::try_from(n.sig).ok()?;
    if sig == 0 {
        return None;
    }
    // Below 1500: Cody-Waite reduction mod pi/64 (exact for |k| < 2^15).
    if n.top() <= 10 {
        let ax = wide_dd::dd_of_f80(&Num { neg: false, ..*n })?;
        if ax.hi < 1500.0 {
            let kf = dd::nearest_int(ax.hi * f64::from_bits(t::SCALES[2]));
            let k = dd::to_i32(kf) & 127;
            let r = exp_log::reduce(ax, kf, &t::PI64_CW);
            let u = r.sqr().neg();
            let sr = r.mul(dd::horner(u, &t::INV_ODD_FACT[..8], 4));
            let cr = dd::horner(u, &t::INV_EVEN_FACT[..8], 4);
            let s = Dd::of(t::SIN_K_PI64[k as usize]);
            let c = Dd::of(t::SIN_K_PI64[((k + 32) & 127) as usize]);
            return Some((s.mul(cr).add(c.mul(sr)), c.mul(cr).sub(s.mul(sr))));
        }
    }
    // Large arguments: exact Payne-Hanek reduction on the 64-bit significand.
    let lz = sig.leading_zeros();
    let m = sig << lz;
    let e = n.exp - lz as i32;
    if !(-97..=16320).contains(&e) {
        return None;
    }
    let p = (e + 126) as usize;
    let (w, r) = (p / 64, (p % 64) as u32);
    let g = |i: usize| {
        let a = two_over_pi_word(w + i);
        if r == 0 { a } else { (a << r) | (two_over_pi_word(w + i + 1) >> (64 - r)) }
    };
    let mu = u128::from(m);
    let p3 = mu * u128::from(g(3));
    let p2 = mu * u128::from(g(2));
    let p1 = mu * u128::from(g(1));
    let s1 = (p3 >> 64) + (p2 & M64);
    let s2 = (s1 >> 64) + (p2 >> 64) + (p1 & M64);
    let l3 = ((s2 >> 64) as u64).wrapping_add((p1 >> 64) as u64).wrapping_add(m.wrapping_mul(g(0)));
    let q = (l3 >> 62) as u32;
    let gh = (u128::from(l3) << 66) | ((s2 & M64) << 2) | ((s1 & M64) >> 62);
    let gl = ((s1 & M64) << 66) | ((p3 & M64) << 2);
    let (q, negf, gh, gl) = if gh >> 127 != 0 {
        let lo = gl.wrapping_neg();
        ((q + 1) & 3, true, (!gh).wrapping_add(u128::from(lo == 0)), lo)
    } else {
        (q, false, gh, gl)
    };
    // Convert 256-bit |f| = (gh * 2^128 + gl) * 2^-256 into Dd; decline if extraordinarily tiny.
    let f_dd = if gh == 0 {
        return None;
    } else {
        let flz = gh.leading_zeros();
        if flz > 90 {
            return None;
        }
        let v = if flz == 0 { gh } else { (gh << flz) | (gl >> (128 - flz)) };
        let mag = wide_dd::dd_of_u128(v, -128 - flz as i32);
        if negf { mag.neg() } else { mag }
    };
    let theta = f_dd.mul(Dd::of(ft::PI_DD).scale(0.5));
    let sr = sin_small_dd(theta);
    let cr = cos_small_dd(theta);
    Some(match q & 3 {
        0 => (sr, cr),
        1 => (cr, sr.neg()),
        2 => (sr.neg(), cr.neg()),
        _ => (cr.neg(), sr),
    })
}

/// `2` moved slightly below in magnitude (`2 - delta`), avoiding `Mp` allocation for `erfc(x <= -7)`.
#[inline]
fn beside_two_below<F: Float>(mode: Rounding) -> (F, Status) {
    let (r, flags) = float::round::<F>(Exact { neg: false, sig: (1u128 << 127) - 1, exp: -126, sticky: true }, mode);
    (r, float::range_errno(r, Status::flags(flags)))
}

// ----------------------------------------------------------------------------- erf / erfc

/// `erf(ax)` for `2^-55 <= ax < 7.0` in double-double, accurate to `< 2^-103` relative.
fn erf_pos_body(ax: Dd) -> Dd {
    let h = ax.hi;
    if h < 1.0 {
        let z = ax.sqr();
        let u = z.scale(2.0).add_f64(-1.0);
        return ax.mul(clenshaw(u, &ft::ERF_0_1_DD, &ft::ERF_0_1_F64));
    }
    if h < 4.0 {
        if h < 2.0 {
            if h < 1.5 {
                clenshaw(ax.scale(4.0).add_f64(-5.0), &ft::ERF_10_15_DD, &ft::ERF_10_15_F64)
            } else {
                clenshaw(ax.scale(4.0).add_f64(-7.0), &ft::ERF_15_20_DD, &ft::ERF_15_20_F64)
            }
        } else if h < 3.0 {
            if h < 2.5 {
                clenshaw(ax.scale(4.0).add_f64(-9.0), &ft::ERF_20_25_DD, &ft::ERF_20_25_F64)
            } else {
                clenshaw(ax.scale(4.0).add_f64(-11.0), &ft::ERF_25_30_DD, &ft::ERF_25_30_F64)
            }
        } else if h < 3.5 {
            clenshaw(ax.scale(4.0).add_f64(-13.0), &ft::ERF_30_35_DD, &ft::ERF_30_35_F64)
        } else {
            clenshaw(ax.scale(4.0).add_f64(-15.0), &ft::ERF_35_40_DD, &ft::ERF_35_40_F64)
        }
    } else if h < 5.0 {
        clenshaw(ax.scale(2.0).add_f64(-9.0), &ft::ERF_40_50_DD, &ft::ERF_40_50_F64)
    } else if h < 6.0 {
        clenshaw(ax.scale(2.0).add_f64(-11.0), &ft::ERF_50_60_DD, &ft::ERF_50_60_F64)
    } else {
        clenshaw(ax.scale(2.0).add_f64(-13.0), &ft::ERF_60_70_DD, &ft::ERF_60_70_F64)
    }
}

/// `erfl(x)` in double-double with Ziv rounding test (`F` is x87 `F80`).
pub(super) fn f80_erf_dd<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    let n = float::decode(x);
    if n.kind != Kind::Finite {
        return None;
    }
    let top = n.top();
    if top < -55 {
        let (m, e) = wide_dd::dd_of_f80_scaled(&n)?;
        let v = m.mul(Dd::of(ft::TWO_OVER_SQRT_PI_DD));
        return wide_dd::decide::<F>(v, e, 98, mode);
    }
    if top >= 3 {
        return Some(near_one(n.neg, false, mode));
    }
    let ax = wide_dd::dd_of_f80(&Num { neg: false, ..n })?;
    if ax.hi >= 7.0 {
        return Some(near_one(n.neg, false, mode));
    }
    let v = erf_pos_body(ax);
    let v = if n.neg { v.neg() } else { v };
    wide_dd::decide::<F>(v, 0, 94, mode)
}

/// `erfcl(x)` in double-double with Ziv rounding test (`F` is x87 `F80`).
pub(super) fn f80_erfc_dd<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    let n = float::decode(x);
    if n.kind != Kind::Finite {
        return None;
    }
    let top = n.top();
    if top < -100 {
        return Some(near_one(false, n.neg, mode));
    }
    if n.neg {
        if top >= 3 {
            return Some(beside_two_below::<F>(mode));
        }
        let ax = wide_dd::dd_of_f80(&Num { neg: false, ..n })?;
        if ax.hi >= 7.0 {
            return Some(beside_two_below::<F>(mode));
        }
        let e = if top < -55 { ax.mul(Dd::of(ft::TWO_OVER_SQRT_PI_DD)) } else { erf_pos_body(ax) };
        let v = Dd::from(1.0).add(e);
        return wide_dd::decide::<F>(v, 0, 94, mode);
    }
    if top < 0 {
        let ax = wide_dd::dd_of_f80(&n)?;
        let e = if top < -55 { ax.mul(Dd::of(ft::TWO_OVER_SQRT_PI_DD)) } else { erf_pos_body(ax) };
        let v = Dd::from(1.0).sub(e);
        return wide_dd::decide::<F>(v, 0, 91, mode);
    }
    if top >= 7 {
        return Some(elem::underflow(false, mode));
    }
    let ax = wide_dd::dd_of_f80(&n)?;
    if ax.hi >= 106.8 {
        return Some(elem::underflow(false, mode));
    }
    if ax.hi >= 106.4 {
        return None;
    }
    let (ev, es) = wide_dd::exp_neg_sq_f80(&n)?;
    let t = Dd::from(1.0).div(ax);
    let erfcx = if ax.hi < 16.0 {
        let fx = if ax.hi < 2.0 {
            clenshaw(t.scale(4.0).add_f64(-3.0), &ft::ERFCX_1_2_DD, &ft::ERFCX_1_2_F64)
        } else if ax.hi < 4.0 {
            clenshaw(t.scale(8.0).add_f64(-3.0), &ft::ERFCX_2_4_DD, &ft::ERFCX_2_4_F64)
        } else if ax.hi < 8.0 {
            clenshaw(t.scale(16.0).add_f64(-3.0), &ft::ERFCX_4_8_DD, &ft::ERFCX_4_8_F64)
        } else {
            clenshaw(t.scale(32.0).add_f64(-3.0), &ft::ERFCX_8_16_DD, &ft::ERFCX_8_16_F64)
        };
        fx.mul(t)
    } else {
        let w = t.sqr();
        let u = w.scale(512.0).add_f64(-1.0);
        clenshaw(u, &ft::ERFCX_ASYMP_DD, &ft::ERFCX_ASYMP_F64).mul(t).mul(Dd::of(ft::INV_SQRT_PI_DD))
    };
    let v = ev.mul(erfcx);
    wide_dd::decide::<F>(v, es, 92, mode)
}

// ----------------------------------------------------------------------------- lgamma / tgamma

/// Stirling's series `ln Gamma(y)` for `y >= 16.0` as `(value, abs_err_bound)`.
fn stirling_dd(y: Dd) -> (Dd, f64) {
    let ln_y = exp_log::log_dd(y);
    let inv = Dd::from(1.0).div(y);
    let inv2 = inv.sqr();
    let mut tail = 0.0f64;
    for &bits in ft::STIRLING_F64.iter().rev() {
        tail = tail * inv2.hi + f64::from_bits(bits);
    }
    let mut acc = Dd::from(tail);
    for &bits in ft::STIRLING_DD.iter().rev() {
        acc = acc.mul(inv2).add(Dd::of(bits));
    }
    let s = acc.mul(inv);
    let res = y.add_f64(-0.5).mul(ln_y).sub(y).add(Dd::of(ft::HALF_LN_2PI_DD)).add(s);
    let eps = (dd::abs(y.hi) * dd::abs(ln_y.hi) + 1.0) * E97;
    (res, eps)
}

/// `ln Gamma(1 + t)` for `|t| <= 0.25`, `t != 0`, using `ln Gamma(1 + t) = t * Q2(t) - ln(1 + t)`.
fn lgamma_near_one(t: Dd) -> (Dd, f64) {
    let u = t.scale(4.0);
    let q = clenshaw(u, &ft::LG2_Q_DD, &ft::LG2_Q_F64);
    let ln1pt = if dd::abs(t.hi) < 0.0078125 {
        wide_dd::ln1p_series(t)
    } else {
        exp_log::log_dd(Dd::from(1.0).add(t))
    };
    let res = t.mul(q).sub(ln1pt);
    (res, dd::abs(res.hi) * E94)
}

/// `ln Gamma(x)` for `x >= 0.25` and `x < 2^900` as `(value, abs_err_bound)`.
fn lgamma_pos_dd(x: Dd) -> Option<(Dd, f64)> {
    let h = x.hi;
    if h >= 16.0 {
        return Some(stirling_dd(x));
    }
    if (1.75..2.25).contains(&h) {
        let t = x.add_f64(-2.0);
        if t.hi == 0.0 {
            return None;
        }
        let u = t.scale(4.0);
        let q = clenshaw(u, &ft::LG2_Q_DD, &ft::LG2_Q_F64);
        let res = t.mul(q);
        return Some((res, dd::abs(res.hi) * E94));
    }
    if (0.75..1.25).contains(&h) {
        let t = x.add_f64(-1.0);
        if t.hi == 0.0 {
            return None;
        }
        return Some(lgamma_near_one(t));
    }
    // Shift up to [16, 17): [0.25, 0.75), [1.25, 1.75), [2.25, 16.0).
    // RANGE: h in [0.25, 16.0) here (h >= 16.0 returned above).
    let k = (16 - (h as i32)).max(1);
    let mut prod = x;
    for j in 1..k {
        prod = prod.mul(x.add_f64(f64::from(j)));
    }
    let (st, st_eps) = stirling_dd(x.add_f64(f64::from(k)));
    let ln_p = exp_log::log_dd(prod);
    let res = st.sub(ln_p);
    let eps = st_eps + (dd::abs(st.hi) + dd::abs(ln_p.hi) + 1.0) * E97;
    Some((res, eps))
}

/// Reflection for non-integer `x <= -0.25`: `(ln|Gamma(x)|, abs_err_bound, signgam)`.
fn lgamma_neg_reflect(n: &Num) -> Option<(Dd, f64, i32)> {
    if n.exp >= 0 || n.exp < -65 {
        return None;
    }
    let sh = (-n.exp) as u32;
    let ip = (n.sig >> sh) as u64;
    let mask = (1u128 << sh) - 1;
    let frac_bits = n.sig & mask;
    if frac_bits == 0 {
        return None;
    }
    let half = 1u128 << (sh - 1);
    let (m_odd, f_bits, f_neg) = if frac_bits > half {
        (((ip.wrapping_add(1)) & 1) != 0, (1u128 << sh) - frac_bits, false)
    } else {
        ((ip & 1) != 0, frac_bits, true)
    };
    let sign = if m_odd ^ f_neg { -1 } else { 1 };
    let ln_sin = if f_bits == half {
        Dd::from(0.0)
    } else {
        let af = wide_dd::dd_of_u128(f_bits, n.exp);
        let s = if af.hi <= 0.25 {
            sin_small_dd(af.mul(Dd::of(ft::PI_DD)))
        } else {
            let g = Dd::from(0.5).sub(af);
            cos_small_dd(g.mul(Dd::of(ft::PI_DD)))
        };
        exp_log::log_dd(s)
    };
    let ax = wide_dd::dd_of_f80(&Num { neg: false, ..*n })?;
    let one_minus_x = Dd::from(1.0).add(ax);
    let (lg1mx, eps1mx) = lgamma_pos_dd(one_minus_x)?;
    let lg = Dd::of(ft::LN_PI_DD).sub(ln_sin).sub(lg1mx);
    let eps = eps1mx + (dd::abs(ln_sin.hi) + dd::abs(lg1mx.hi) + 2.0) * E96;
    Some((lg, eps, sign))
}

/// `lgammal(x)` and `signgam` in double-double with Ziv rounding test (`F` is x87 `F80`).
pub(super) fn f80_lgamma_dd<F: Float>(x: F, mode: Rounding) -> Option<((F, Status), i32)> {
    let n = float::decode(x);
    if n.kind != Kind::Finite {
        return None;
    }
    let top = n.top();
    if !n.neg {
        // Exact zeros at x = 1, 2: defer to accurate path.
        if (top == 0 || top == 1) && n.sig.is_power_of_two() {
            return None;
        }
        if top >= 16371 {
            return Some((elem::overflow(false, mode), 1));
        }
        if top >= 900 {
            if top >= 16370 {
                return None;
            }
            let (m, e) = wide_dd::dd_of_f80_scaled(&n)?;
            let ln_x = wide_dd::ln_kernel(n.sig, n.exp);
            let res = m.mul(ln_x.add_f64(-1.0));
            return wide_dd::decide::<F>(res, e, 96, mode).map(|r| (r, 1));
        }
        if top < -2 {
            // 0 < x < 0.25: ln Gamma(x) = ln Gamma(1 + x) - ln x.
            let ln_x = wide_dd::ln_kernel(n.sig, n.exp);
            let res = if top < -110 {
                ln_x.neg()
            } else if top < -55 {
                let xd = wide_dd::dd_of_f80(&n)?;
                ln_x.neg().sub(Dd::of(ft::EULER_DD).mul(xd))
            } else {
                let xd = wide_dd::dd_of_f80(&n)?;
                let (lg1px, _) = lgamma_near_one(xd);
                lg1px.sub(ln_x)
            };
            return wide_dd::decide::<F>(res, 0, 94, mode).map(|r| (r, 1));
        }
        let xd = wide_dd::dd_of_f80(&n)?;
        let (res, eps) = lgamma_pos_dd(xd)?;
        return wide_dd::decide_abs::<F>(res, 0, eps, mode).map(|r| (r, 1));
    }
    // Negative x: poles at negative integers defer to accurate path.
    if wide::integer(&n).0 {
        return None;
    }
    if top < -2 {
        // -0.25 < x < 0: ln|Gamma(x)| = ln Gamma(1 + x) - ln|x|, both positive, signgam = -1.
        let ln_ax = wide_dd::ln_kernel(n.sig, n.exp);
        let res = if top < -110 {
            ln_ax.neg()
        } else if top < -55 {
            let xd = wide_dd::dd_of_f80(&n)?;
            ln_ax.neg().sub(Dd::of(ft::EULER_DD).mul(xd))
        } else {
            let xd = wide_dd::dd_of_f80(&n)?;
            let (lg1px, _) = lgamma_near_one(xd);
            lg1px.sub(ln_ax)
        };
        return wide_dd::decide::<F>(res, 0, 94, mode).map(|r| (r, -1));
    }
    let (lg, eps, sign) = lgamma_neg_reflect(&n)?;
    wide_dd::decide_abs::<F>(lg, 0, eps, mode).map(|r| (r, sign))
}

/// `tgammal(x)` in double-double with Ziv rounding test (`F` is x87 `F80`).
pub(super) fn f80_tgamma_dd<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    let n = float::decode(x);
    if n.kind != Kind::Finite {
        return None;
    }
    // All integers (poles for x <= 0, exact factorials or overflow for x > 0) go to accurate path.
    if wide::integer(&n).0 {
        return None;
    }
    let top = n.top();
    // Tiny |x| < 2^-55: Gamma(x) = 1/x - gamma + O(x).
    if top < -55 {
        if top <= -16382 || (n.sig.is_power_of_two() && top < -110) {
            return None;
        }
        let (m, e) = wide_dd::dd_of_f80_scaled(&n)?;
        let inv_m = Dd::from(1.0).div(m);
        let v = if top < -110 {
            inv_m
        } else {
            // 1/x - gamma = (1/m - gamma * 2^e) * 2^-e; e in [-110, -56] so 2^e is normal.
            inv_m.sub(Dd::of(ft::EULER_DD).scale(dd::pow2(e)))
        };
        return wide_dd::decide::<F>(v, -e, 95, mode);
    }
    if !n.neg {
        if top >= 11 {
            return Some(elem::overflow(false, mode));
        }
        let xd = wide_dd::dd_of_f80(&n)?;
        if xd.hi >= 1756.0 {
            return Some(elem::overflow(false, mode));
        }
        if xd.hi >= 1754.0 {
            return None;
        }
        if xd.hi < 16.0 {
            // RANGE: xd.hi in [2^-55, 16.0) here (tiny |x| returned above).
            let k = (16 - (xd.hi as i32)).max(1);
            let mut prod = xd;
            for j in 1..k {
                prod = prod.mul(xd.add_f64(f64::from(j)));
            }
            let (lg_y, eps_y) = stirling_dd(xd.add_f64(f64::from(k)));
            let (ev, es) = wide_dd::exp_dd_wide(lg_y)?;
            let r = ev.div(prod);
            let rel = 1.02 * eps_y + E96;
            return wide_dd::decide_abs::<F>(r, es, dd::abs(r.hi) * rel, mode);
        }
        let (lg, eps) = stirling_dd(xd);
        let (ev, es) = wide_dd::exp_dd_wide(lg)?;
        let rel = 1.02 * eps + E98;
        return wide_dd::decide_abs::<F>(ev, es, dd::abs(ev.hi) * rel, mode);
    }
    // Negative non-integer x with |x| >= 2^-55.
    if top < -2 {
        // -0.25 < x <= -2^-55: Gamma(x) = exp(ln Gamma(1 + x)) / x.
        let xd = wide_dd::dd_of_f80(&n)?;
        let (lg1px, eps1) = lgamma_near_one(xd);
        let (ev, es) = wide_dd::exp_dd_wide(lg1px)?;
        let r = ev.div(xd);
        let rel = 1.02 * eps1 + E96;
        return wide_dd::decide_abs::<F>(r, es, dd::abs(r.hi) * rel, mode);
    }
    let (lg, eps, sign) = lgamma_neg_reflect(&n)?;
    if lg.hi > 11_360.0 && eps < 1.0 {
        return Some(elem::overflow(sign < 0, mode));
    }
    if lg.hi < -11_405.0 && eps < 1.0 {
        return Some(elem::underflow(sign < 0, mode));
    }
    if lg.hi > 11_350.0 || lg.hi < -11_340.0 || eps >= 0.01 {
        return None;
    }
    let (ev, es) = wide_dd::exp_dd_wide(lg)?;
    let v = if sign < 0 { ev.neg() } else { ev };
    let rel = 1.02 * eps + E98;
    wide_dd::decide_abs::<F>(v, es, dd::abs(v.hi) * rel, mode)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use super::*;
    use crate::float::F80;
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
    }

    fn f80(v: f64) -> F80 {
        float::convert::<f64, F80>(v, Rounding::Nearest).0
    }

    fn f80_raw(neg: bool, sig: u64, top: i32) -> F80 {
        let be = (top + 16383) as u128;
        F80((u128::from(neg) << 79) | (be << 64) | u128::from(sig | (1 << 63)))
    }

    /// Spec §10.3 (D-10.13): `erfl` double-double tier matches `erf_accurate` bit-for-bit
    /// (value and status) across all four rounding modes, edge values, and dense random grids.
    #[test]
    fn f80_erf_matches_accurate_all_modes() {
        let edges = [
            0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN,
            1e-300, -1e-300, 1e-20, -1e-20, 1e-5, 0.5, 0.9999999999999, 1.0, 1.0000000000001,
            1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 5.0, 6.0, 6.9999, 7.0, 7.0001, 12.0, 100.0, -7.0,
        ];
        for &v in &edges {
            let x = f80(v);
            for mode in MODES {
                assert_eq!(special::erf(x, mode), special::erf_accurate(x, mode), "erf({v}) {mode:?}");
            }
        }
        // Subnormal and huge x87 values, plus exact boundaries 1 - 2^-64 and 7 - 2^-61.
        let special_f80 = [
            F80(1), // smallest positive subnormal
            F80((1u128 << 79) | 1),
            f80_raw(false, 1 << 63, -16380),
            f80_raw(false, u64::MAX, -1), // 1 - 2^-64
            f80_raw(true, u64::MAX, -1),
            f80_raw(false, 1 << 63, 16383),
            f80_raw(true, 1 << 63, 16383),
        ];
        for x in special_f80 {
            for mode in MODES {
                assert_eq!(special::erf(x, mode), special::erf_accurate(x, mode), "erf({x:?}) {mode:?}");
            }
        }
        let mut g = Rng(0x1234_5678_9abc_def1);
        let mut decided_count = 0usize;
        let mut total = 0usize;
        for _ in 0..800 {
            let neg = g.next() & 1 != 0;
            let top = [-80, -56, -55, -10, -2, -1, 0, 1, 2, 3][(g.next() as usize) % 10];
            let x = f80_raw(neg, g.next(), top);
            for mode in MODES {
                total += 1;
                if f80_erf_dd(x, mode).is_some() {
                    decided_count += 1;
                }
                assert_eq!(special::erf(x, mode), special::erf_accurate(x, mode), "erf({x:?}) {mode:?}");
            }
        }
        assert!(decided_count * 100 >= total * 99, "erf decided {decided_count}/{total}");
    }

    /// Spec §10.3 (D-10.13): `erfcl` double-double tier matches `erfc_accurate` bit-for-bit
    /// across all four rounding modes, edge values, underflow boundary, and random grids.
    #[test]
    fn f80_erfc_matches_accurate_all_modes() {
        let edges = [
            0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN,
            1e-300, -1e-300, 1e-20, -1e-20, 0.5, -0.5, 0.999999999, 1.0, 1.000000001,
            1.9999, 2.0, 3.9999, 4.0, 7.0, -7.0, 8.0, 15.999, 16.0, 16.001,
            25.0, 50.0, 100.0, 106.3, 106.5, 106.7, 106.78, 106.8, 107.0, 200.0, -200.0,
        ];
        for &v in &edges {
            let x = f80(v);
            for mode in MODES {
                assert_eq!(special::erfc(x, mode), special::erfc_accurate(x, mode), "erfc({v}) {mode:?}");
            }
        }
        let special_f80 = [
            F80(1),
            f80_raw(false, u64::MAX, -1), // 1 - 2^-64
            f80_raw(false, (1 << 63) | 1, 0), // 1 + 2^-63
            f80_raw(true, u64::MAX, 2), // -(8 - 2^-61)
            f80_raw(false, 1 << 63, -101),
            f80_raw(true, 1 << 63, -101),
            f80_raw(false, 1 << 63, 16383),
        ];
        for x in special_f80 {
            for mode in MODES {
                assert_eq!(special::erfc(x, mode), special::erfc_accurate(x, mode), "erfc({x:?}) {mode:?}");
            }
        }
        let mut g = Rng(0x9876_5432_1fed_cba3);
        let mut decided_count = 0usize;
        let mut total = 0usize;
        for _ in 0..800 {
            let neg = g.next() & 3 == 0;
            let top = if neg {
                [-90, -56, -2, -1, 0, 1, 2, 3][(g.next() as usize) % 8]
            } else {
                [-90, -56, -1, 0, 1, 2, 3, 4, 5, 6][(g.next() as usize) % 10]
            };
            let x = f80_raw(neg, g.next(), top);
            for mode in MODES {
                total += 1;
                if f80_erfc_dd(x, mode).is_some() {
                    decided_count += 1;
                }
                assert_eq!(special::erfc(x, mode), special::erfc_accurate(x, mode), "erfc({x:?}) {mode:?}");
            }
        }
        assert!(decided_count * 100 >= total * 95, "erfc decided {decided_count}/{total}");
    }

    /// Spec §10.3 (D-10.13): `lgammal` and `tgammal` double-double tiers match `*_accurate`
    /// bit-for-bit (value, status, and `signgam`) across all four rounding modes.
    #[test]
    fn f80_gamma_matches_accurate_all_modes() {
        let edges = [
            0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN,
            1e-300, -1e-300, 1e-20, -1e-20, 0.1, -0.1, 0.25, -0.25, 0.5, -0.5,
            0.75, -0.75, 0.999999, 1.0, 1.000001, 1.25, 1.4616321449683622, 1.5, -1.5,
            1.75, 1.999999, 2.0, 2.000001, 2.25, 2.5, -2.5, 3.0, -3.0, 3.5, -3.5,
            10.5, -10.5, 15.9, 16.0, 16.1, 20.0, 21.0, 22.0, 50.5, 100.25,
            -16.25, -50.75, -100.125, -1750.5, 1750.5, 1755.5, 1756.0, 2000.0, 1e200,
        ];
        for &v in &edges {
            let x = f80(v);
            for mode in MODES {
                assert_eq!(special::lgamma(x, mode), special::lgamma_accurate(x, mode), "lgamma({v}) {mode:?}");
                assert_eq!(special::tgamma(x, mode), special::tgamma_accurate(x, mode), "tgamma({v}) {mode:?}");
            }
        }
        // Near zeros of lgamma (1, 2, negative zeros around -3.04, -3.98), near poles (-1 - 2^-63),
        // subnormals, and huge exponents.
        let special_f80 = [
            F80(1),
            F80((1u128 << 79) | 1),
            f80_raw(false, (1 << 63) | 1, 0), // 1 + 2^-63
            f80_raw(false, u64::MAX, -1), // 1 - 2^-64
            f80_raw(false, (1 << 63) | 1, 1), // 2 + 2^-62
            f80_raw(false, u64::MAX, 0), // 2 - 2^-63
            f80_raw(true, (1 << 63) | 1, 0), // -1 - 2^-63
            f80_raw(true, u64::MAX, -1), // -1 + 2^-64
            f80_raw(false, 1 << 63, -200),
            f80_raw(true, 1 << 63, -200),
            f80_raw(false, (1 << 63) | 12345, -200),
            f80_raw(false, (1 << 63) | 777, 1000),
            f80_raw(false, (1 << 63) | 777, 16360),
            f80_raw(false, (1 << 63) | 777, 16375),
        ];
        for x in special_f80 {
            for mode in MODES {
                assert_eq!(special::lgamma(x, mode), special::lgamma_accurate(x, mode), "lgamma({x:?}) {mode:?}");
                assert_eq!(special::tgamma(x, mode), special::tgamma_accurate(x, mode), "tgamma({x:?}) {mode:?}");
            }
        }
        let mut g = Rng(0xfeed_face_cafe_beef);
        let mut lg_dec = 0usize;
        let mut tg_dec = 0usize;
        let mut total = 0usize;
        for _ in 0..600 {
            let neg = g.next() & 3 == 0;
            let top = if neg {
                [-70, -10, -3, -2, -1, 0, 1, 2, 3, 5, 8][(g.next() as usize) % 11]
            } else {
                [-70, -10, -3, -2, -1, 0, 1, 2, 3, 4, 6, 9, 10][(g.next() as usize) % 13]
            };
            // Ensure non-integer on random sweep.
            let x = f80_raw(neg, g.next() | 1, top);
            for mode in MODES {
                total += 1;
                if f80_lgamma_dd(x, mode).is_some() {
                    lg_dec += 1;
                }
                if f80_tgamma_dd(x, mode).is_some() {
                    tg_dec += 1;
                }
                assert_eq!(special::lgamma(x, mode), special::lgamma_accurate(x, mode), "lgamma({x:?}) {mode:?}");
                assert_eq!(special::tgamma(x, mode), special::tgamma_accurate(x, mode), "tgamma({x:?}) {mode:?}");
            }
        }
        assert!(lg_dec * 100 >= total * 95, "lgamma decided {lg_dec}/{total}");
        assert!(tg_dec * 100 >= total * 90, "tgamma decided {tg_dec}/{total}");
    }
}
