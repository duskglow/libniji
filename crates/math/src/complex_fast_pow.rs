//! The quick and middle tiers of `cpow` and `cpowf` (spec §10.5, D-10.53):
//! `z^w = e^E·cis Φ` with `w = c + id`, `L = log z = ℓr + iℓi` (principal branch),
//! `E = c·ℓr − d·ℓi`, `Φ = d·ℓr + c·ℓi`. Every special, degenerate or out-of-range operand, and
//! every part neither tier decides, takes the 384-bit route ([`crate::complex::cpow_route`]).
//!
//! **Error of `E` and `Φ`.** With `ℓr`, `ℓi` double-doubles within `er`, `ei` (absolute), the
//! four products by [`Dd::mul_f64`] (`3u²/2 + 4u³`, Joldes, Muller and Popescu, ACM TOMS 44(2),
//! 2017, Alg. 9) and the sum by [`Dd::add`] (`3u²/(1 − 4u)` of the result, Alg. 6):
//! `eE = |c|·er + |d|·ei + DD_REL·(|c·ℓr| + |d·ℓi|)`, `eΦ = |d|·er + |c|·ei + DD_REL·(|d·ℓr| +
//! |c·ℓi|)`, `DD_REL = 2^-102` (proved `2^-103.3`). What reaches a part is ABSOLUTE in `E` and
//! `Φ`: `e^(E+δ) = e^E·(1 + δ + O(δ²))` and `|cos', sin'| <= 1`; so near `|z| = 1` an absolute
//! bound on `ℓr` suffices. Both must be below `2^-30` (else decline), so the second-order terms
//! fit in the factor `W30 = 1 + 2^-29`, which also covers the `double` evaluation of the bound.
//!
//! **Part bound.** `P = V ⊗ T` ([`Dd::mul`], `2^-102.6`), `A = |V.hi|`, `B = |T.hi|`, `V·2^m ≈
//! e^E` within `ev` (absolute in `V`), `T ≈ cos Φ` or `sin Φ` within `et` (absolute):
//! `|part·2^-m − P| <= ((ev + A·eE)·B + A·(et + eΦ) + PROD·A·B)·W30` (as `cexp`'s proof in
//! [`super`], plus the two argument errors).
//!
//! **Quick tier.** `L` from [`super::clog_parts`] (`ℓi` within `2^-65` relative: the
//! bottleneck), `V` from [`fast64::exp_kernel`] on [`fast64::reduce_pow`] (`E.lo` folded: at most
//! `2^-97` absolute more, `EXP_FOLD = 2^-96` added to `eE`), `ev` = [`fast64::exp_eps`]; `T` from
//! the trig kernels with `Φ.lo` folded into the reduced argument by two 2Sums (at most `2^-110`
//! more, inside [`trig::eps`]'s `2^-89` reduction term; `|r| < 2^-5.34` still).
//!
//! **Middle tier** (cold; only a part the quick test declines): `ℓr = ln(s)/2`, `s = x² + y²`
//! ([`super::sum_squares`], `2^-104.4` relative, so `ℓr` moves by at most `2^-105.4 < 1.52u²`)
//! by [`crate::exp_log::log_dd`] (proved [`crate::exp_log::LOG_DD_REL`] `= 32u²` relative):
//! `er = LR_REL·|ℓr| + LR_ABS`; `ℓi` by [`crate::trig::atan_dd`] (proved
//! [`crate::trig::ATAN_DD_REL`] `= 36u²`) of `|y|/|x|` ([`Dd::div`], `5u²`, which moves atan by
//! at most as much relative), then `π − θ` for `x < 0` (`θ <= π/2 <= π − θ`; the subtraction
//! `3u²`, `2·PI_2` within `2u²`): `ei = LI_REL·|ℓi|`, `LI_REL = ATAN_DD_REL + 10.01u²`, all
//! times `1 + 2^-49` for `|ℓ.hi|` standing for `|ℓ|`. `V = e^E` from
//! [`crate::wide_dd::exp_dd`] (`2^-103`) times `1 + E.lo + E.lo²/2` (`|E.lo| <= 2^-44`), `T` by
//! [`sin_or_cos_dd`] (`2^-100` absolute: `cexp`'s middle proof, `Φ.lo` added to the reduced
//! argument, `2^-105` more), the part bound `(A·B + A)·MID_EPS` of `cexp`'s middle tier plus
//! the argument terms. The tests recheck each proof's table facts and that every constant
//! covers its proof (a bound made 2x too small fails), and pin the tiers to the 384-bit route.
//!
//! **Strict test** ([`strict`]): a part is answered only when the interval `P ± eps` holds no
//! `double` and no midpoint (`|P.lo| > eps`, then [`super::round`]). The parts of `z^w` may be
//! `double`s (`(3+4i)^1.5 = 2 + 11i`) and, for `d != 0`, no theorem excludes rational parts, so
//! exactness is never assumed: such operands decline and the route decides value and flags.
//! Expected declines (the bound over an ulp): quick about `2^-10` per part, middle about
//! `2^-44` per quick decline for `|w·log z| <= 2^4` (`cpow_decline_rates` measures both).
//!
//! **`float`** ([`cpowf`]): the quick tier's parts from the widened operands, rounded by
//! [`round32`]: answered when `P ± eps` lies strictly between two neighbours of the 25-bit grid
//! (the `float`s and their midpoints), in every mode; the route otherwise.

#![allow(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_possible_wrap)] // exponent fields and format conversions of checked range

use super::{
    t, Part, COS_DD, HALF_PI, L1P_REL, LOG_EXTRA, MID_EPS, NEAR_HI, NEAR_LO, PROD, SIN_DD, TWO_OVER_PI, WIDEN,
    W_ERR, X_MAX, X_MIN, Y_MAX, Y_MIN,
};
use crate::dd::{self, Dd};
use crate::fast32;
use crate::fast64;
use crate::float::Float;
use crate::status::{Flags, Rounding, Status};
use crate::trig;

/// `2^-102`: the products' and the sum's relative bound (proved `2^-103.3`).
const DD_REL: f64 = f64::from_bits(0x3990_0000_0000_0000);
/// `2^-61`: `exp_quick_parts(e.hi)` + `vh·e.lo` relative bound (proved `0.72·2^-61`).
const EXP_Q_REL: f64 = f64::from_bits(0x3c20_0000_0000_0000);
/// `2^-62`: `atan2_abs_quick` relative bound (proved `2^-64`).
const ARG_Q_REL: f64 = f64::from_bits(0x3c10_0000_0000_0000);
/// `2^-88`: `trig::quick::plain::sincos_parts_dd` absolute reduction error floor.
const TRIG_Q_ABS: f64 = f64::from_bits(0x3a70_0000_0000_0000);
/// `2^-53`: unit roundoff of `double` for [`cpowf_quick`]'s error propagation.
const U53: f64 = f64::from_bits(0x3ca0_0000_0000_0000);
/// `2^-30`: the largest argument error the second-order terms allow.
const ARG_MAX: f64 = f64::from_bits(0x3e10_0000_0000_0000);
/// `1 + 2^-29`.
const W30: f64 = f64::from_bits(0x3ff0_0000_0080_0000);
/// `2^-100`: the strict test's slack (as [`fast64::settle`]'s).
const SLACK: f64 = f64::from_bits(0x39b0_0000_0000_0000);
/// `u² = 2^-106` and `1 + 2^-49` (covers `|ℓ.hi|` standing for `|ℓ|`).
const U2: f64 = f64::from_bits(0x3950_0000_0000_0000);
const W49: f64 = f64::from_bits(0x3ff0_0000_0000_0008);
/// The middle tier's logarithm bounds, from the proved ones (module comment): `ℓr` within
/// `LR_REL·|ℓr| + LR_ABS`, `ℓi` within `LI_REL·|ℓi|`.
const LR_REL: f64 = crate::exp_log::LOG_DD_REL * W49;
const LR_ABS: f64 = 1.52 * U2 * W49;
const LI_REL: f64 = (crate::trig::ATAN_DD_REL + 10.01 * U2) * W49;
/// `2^-60` and `2^20`: the range of a nonzero `|c|`, `|d|` (every product stays normal).
const W_LO: f64 = f64::from_bits(0x3c30_0000_0000_0000);
const W_HI: f64 = 1_048_576.0;

/// `a · b` as a double-double reusing pre-split `(ah, al)` and `(bh, bl)` (saves 4 splits in
/// [`exponent`]).
#[inline(always)]
fn mul_presplit(a: Dd, ah: f64, al: f64, b: f64, bh: f64, bl: f64) -> Dd {
    let p = a.hi * b;
    let pe = (((ah * bh - p) + ah * bl) + al * bh) + al * bl;
    dd::fast_two_sum(p, pe + a.lo * b)
}

/// `E`, `Φ` and their absolute bounds from `L` and `w`, or `None` when an error exceeds
/// [`ARG_MAX`] or `w` is out of range.
#[inline(always)]
fn exponent(lr: (Dd, f64), li: (Dd, f64), c: f64, d: f64) -> Option<(Dd, Dd, f64, f64)> {
    let ok = |v: f64| v == 0.0 || (W_LO..=W_HI).contains(&dd::abs(v));
    if !ok(c) || !ok(d) || (c == 0.0 && d == 0.0) {
        return None;
    }
    let ((r, er), (i, ei)) = (lr, li);
    let (ac, ad, ar, ai) = (dd::abs(c), dd::abs(d), dd::abs(r.hi), dd::abs(i.hi));
    let ((rh, rl), (ih, il)) = (dd::split(r.hi), dd::split(i.hi));
    let ((ch, cl), (dh, dl)) = (dd::split(c), dd::split(d));
    let e = mul_presplit(r, rh, rl, c, ch, cl).sub(mul_presplit(i, ih, il, d, dh, dl));
    let f = mul_presplit(r, rh, rl, d, dh, dl).add(mul_presplit(i, ih, il, c, ch, cl));
    let ee = ac * er + ad * ei + DD_REL * (ac * ar + ad * ai);
    let ef = ad * er + ac * ei + DD_REL * (ad * ar + ac * ai);
    if !(ee <= ARG_MAX && ef <= ARG_MAX) || !(X_MIN..=X_MAX).contains(&dd::abs(e.hi)) || !(Y_MIN..Y_MAX).contains(&dd::abs(f.hi)) {
        return None;
    }
    Some((e, f, ee, ef))
}

/// Tier-1 quick `clog(x + iy)` for [`parts`]: `atan2_abs_quick` (`2^-62`) and `log_quick_parts`
/// (`2^-64`) / `log1p_quick_parts` (`2^-63`).
// TIER(complex::cpow_route): Tier-1 quick clog for cpow; cbench_libm cpow
#[inline(always)]
fn clog_parts_quick(x: f64, y: f64) -> Option<[(Dd, f64); 2]> {
    let (ax, ay) = super::window(x, y)?;
    let th = crate::invtrig::atan2_abs_quick(y, x)?;
    let arg = (if y < 0.0 { th.neg() } else { th }, ARG_Q_REL * dd::abs(th.hi));
    let (a, b) = if ax >= ay { (ax, ay) } else { (ay, ax) };
    let (pa, pb) = (dd::two_prod(a, a), dd::two_prod(b, b));
    let (z, eps) = if (NEAR_LO..NEAR_HI).contains(&(pa.hi + pb.hi)) {
        let d = a - 1.0;
        let e = dd::two_sum(a, 1.0);
        let dp = dd::two_prod(d, e.hi);
        let h = dd::two_sum(dp.hi, pb.hi);
        let w = dd::two_sum(h.hi, ((h.lo + dp.lo) + pb.lo) + d * e.lo);
        let (zh, zl) = fast64::quick_log::log1p_quick_parts(w.hi)?;
        let z = dd::fast_two_sum(zh, zl + w.lo / (1.0 + w.hi));
        (z, L1P_REL * dd::abs(zh) + W_ERR * (dd::abs(dp.hi) + pb.hi))
    } else {
        let s = dd::two_sum(pa.hi, pb.hi);
        let s = dd::fast_two_sum(s.hi, s.lo + (pa.lo + pb.lo));
        let (lh, ll) = fast64::quick_log::log_quick_parts(s.hi)?;
        let z = dd::fast_two_sum(lh, ll + s.lo / s.hi);
        (z, fast64::quick_log::RHO * dd::abs(lh) + LOG_EXTRA * (1.0 + dd::abs(lh)))
    };
    Some([(z.scale(0.5), 0.5 * eps * WIDEN), arg])
}

/// The quick tier's parts unscaled with their bounds, `[(Re, eps), (Im, eps)]`, and the scale.
#[inline(always)]
fn parts(x: f64, y: f64, c: f64, d: f64) -> Option<([(Dd, f64); 2], i32)> {
    let [lr, li] = clog_parts_quick(x, y)?;
    if dd::abs(lr.0.hi) < W_LO || dd::abs(li.0.hi) < W_LO {
        return None;
    }
    let (e, f, ee, ef) = exponent(lr, li, c, d)?;
    let (vh, vl, sc) = fast64::quick::exp_quick_parts(e.hi)?;
    let v = dd::fast_two_sum(vh, vl + vh * e.lo);
    let m = ((sc.to_bits() >> 52) & 0x7ff) as i32 - 1023;
    let ((sh, sl), (ch, cl)) = trig::quick::plain::sincos_parts_dd(f.hi, f.lo)?;
    let a = dd::abs(v.hi);
    let ev = a * EXP_Q_REL;
    let (vhi, vlo) = dd::split(v.hi);
    let part = |uh: f64, ul: f64| {
        let (b, (uhh, uhl)) = (dd::abs(uh), dd::split(uh));
        let p = v.hi * uh;
        let pe = (((vhi * uhh - p) + vhi * uhl) + vlo * uhh) + vlo * uhl;
        let q = dd::fast_two_sum(p, pe + (v.hi * ul + v.lo * uh));
        let et = b * trig::quick::RHO + TRIG_Q_ABS;
        (q, ((ev + a * ee) * b + a * (et + ef) + PROD * a * b) * W30)
    };
    Some(([part(ch, cl), part(sh, sl)], m))
}

/// `P·2^m` in `mode` when `P ± eps` holds no `double` and no midpoint, else `None`.
#[inline(always)]
fn strict(p: Dd, eps: f64, m: i32, mode: Rounding) -> Option<f64> {
    if dd::abs(p.lo) <= eps + dd::abs(p.hi) * SLACK {
        return None;
    }
    super::round(p, eps, m, mode)
}

/// `cpow(x + iy, c + id)` in `mode` by the quick tier and, for a part it declines, the middle
/// tier: both parts or `None`.
#[inline(always)]
pub fn cpow(x: f64, y: f64, c: f64, d: f64, mode: Rounding) -> Option<((f64, f64), Status)> {
    let ([(re, er), (im, ei)], m) = parts(x, y, c, d)?;
    let a = match strict(re, er, m, mode) {
        Some(v) => v,
        None => middle(x, y, c, d, Part::Re, mode)?,
    };
    let b = match strict(im, ei, m, mode) {
        Some(v) => v,
        None => middle(x, y, c, d, Part::Im, mode)?,
    };
    Some(((a, b), Status::flags(Flags::INEXACT)))
}

/// `cos Φ` or `sin Φ` of a double-double `Φ` (`2^-30 <= |Φ.hi| < 2^20`) within `2^-100`
/// absolute: [`super::sin_or_cos`] with `Φ.lo` added to the reduced argument.
fn sin_or_cos_dd(phi: Dd, part: Part) -> Dd {
    let n = dd::nearest_int(phi.hi * TWO_OVER_PI);
    let h = dd::two_prod(n, HALF_PI[0]);
    let g = dd::two_prod(n, HALF_PI[1]);
    let r = dd::two_sum(phi.hi, -h.hi).add(Dd::from(-h.lo)).add(g.neg()).add_f64(-(n * HALF_PI[2])).add_f64(phi.lo);
    let z = r.mul(r);
    let q = (dd::to_i32(n) + i32::from(part == Part::Re)) & 3;
    let v = if q & 1 == 0 { r.mul(dd::horner(z, &SIN_DD, 8)) } else { dd::horner(z, &COS_DD, 9) };
    if q & 2 == 0 { v } else { v.neg() }
}

/// The middle tier's part, its bound and its scale (see the module comment).
fn middle_part(x: f64, y: f64, c: f64, d: f64, part: Part) -> Option<(Dd, f64, i32)> {
    let (ax, ay) = super::window(x, y)?;
    let lr = crate::exp_log::log_dd(super::sum_squares(ax, ay)).scale(0.5);
    let th = crate::trig::atan_dd(Dd::from(ay).div(Dd::from(ax)));
    let th = if x < 0.0 { Dd::of(t::PI_2).scale(2.0).sub(th) } else { th };
    let li = if y < 0.0 { th.neg() } else { th };
    let er = LR_REL * dd::abs(lr.hi) + LR_ABS;
    let (e, f, ee, ef) = exponent((lr, er), (li, LI_REL * dd::abs(li.hi)), c, d)?;
    let (v, s) = crate::wide_dd::exp_dd(&crate::float::decode(e.hi))?;
    let v = v.mul(dd::two_sum(1.0, e.lo).add_f64(0.5 * e.lo * e.lo));
    let u = sin_or_cos_dd(f, part);
    let (a, b) = (dd::abs(v.hi), dd::abs(u.hi));
    Some((v.mul(u), ((a * b + a) * MID_EPS + a * b * ee + a * ef) * W30, s))
}

/// One part of `cpow` by the middle tier, for an operand whose quick test declined; `None` sends
/// the operand to the 384-bit route.
#[cold]
#[inline(never)]
fn middle(x: f64, y: f64, c: f64, d: f64, part: Part, mode: Rounding) -> Option<f64> {
    let (p, eps, s) = middle_part(x, y, c, d, part)?;
    strict(p, eps, s, mode)
}

/// `P·2^m` rounded to `float` in `mode` when `P ± eps` lies strictly between two neighbours of
/// the 25-bit grid (so it holds no `float` and no midpoint), normal results only.
fn round32(p: Dd, eps: f64, m: i32, mode: Rounding) -> Option<f32> {
    let v = super::scale(p.hi, m)?;
    let av = dd::abs(v);
    if !(f64::from(f32::MIN_POSITIVE)..=f64::from(f32::MAX)).contains(&av) {
        return None;
    }
    let bits = av.to_bits();
    // The grid step `g` of `av`'s binade and the grid point `k` at or below `av` (exact).
    let g = f64::from_bits(((bits >> 52) - 24) << 52);
    let k = f64::from_bits(bits & !((1u64 << 28) - 1));
    let lo = p.lo * dd::pow2(m);
    let dl = ((av - k) - 0.5 * g) + if v < 0.0 { -lo } else { lo };
    // The rounding of `dl` and of the threshold is below `2^-52·g`.
    let thr = g * (0.5 - SLACK_32) - eps * dd::pow2(m) * (1.0 + SLACK_32);
    if dd::abs(dl) >= thr {
        return None;
    }
    let odd = bits & (1u64 << 28) != 0;
    let (below, above) = if odd { (k - g, k + g) } else { (k, k + 2.0 * g) };
    let mag = match (mode, v < 0.0) {
        (Rounding::Nearest, _) => {
            if odd {
                above
            } else {
                below
            }
        }
        (Rounding::Down, false) | (Rounding::Up, true) | (Rounding::Zero, _) => below,
        _ => above,
    };
    let r = (if v < 0.0 { -mag } else { mag }) as f32;
    r.is_finite().then_some(r)
}

/// `2^-49`: [`round32`]'s margin.
const SLACK_32: f64 = f64::from_bits(0x3ce0_0000_0000_0000);

/// Plain-`f64` first tier for `cpowf` (53-bit intermediates for 24-bit `float` output):
/// `fast32::clog_core` + `fast32::exp_z` + `fast32::trig_core_f64` with per-part error bounds.
// TIER(complex::cpow_route): plain-f64 first tier for cpowf; cbench_libm cpowf
#[inline(always)]
fn cpowf_quick(x: f32, y: f32, c: f32, d: f32, mode: Rounding) -> Option<((f32, f32), Status)> {
    let ok = |v: f32| v == 0.0 || (v.is_normal() && v.abs() <= 1_048_576.0);
    if !ok(c) || !ok(d) || (c == 0.0 && d == 0.0) {
        return None;
    }
    let (lr, li) = fast32::clog_core(x, y)?;
    let (cd, dd_v) = (f64::from(c), f64::from(d));
    let (ac, ad) = (dd::abs(cd), dd::abs(dd_v));
    let (e, phi) = (cd * lr - dd_v * li, dd_v * lr + cd * li);
    if !(-88.0..88.0).contains(&e) {
        return None;
    }
    let (er, ei) = (8.0 * U53 * dd::abs(lr), 12.0 * U53 * dd::abs(li));
    let ee = ac * er + ad * ei + 2.0 * U53 * (ac * dd::abs(lr) + ad * dd::abs(li));
    let ep = ad * er + ac * ei + 2.0 * U53 * (ad * dd::abs(lr) + ac * dd::abs(li));
    if !(ee <= 1.490_116_119_384_765_6e-8 && ep <= 1.490_116_119_384_765_6e-8) {
        return None;
    }
    let ev = fast32::exp_z(e * fast32::INV_L);
    let (s, c_phi) = fast32::trig_core_f64(phi)?;
    let (re, im) = (ev * c_phi, ev * s);
    let e_rel = 280.0 * U53 + ee;
    let t_abs = 26.0 * U53 + ep;
    let finish = |v: f64, tv: f64| -> Option<f32> {
        let av = dd::abs(v);
        if !(f64::from(f32::MIN_POSITIVE)..=f64::from(f32::MAX)).contains(&av) {
            return None;
        }
        let err = (ev * e_rel * dd::abs(tv) + ev * t_abs + U53 * av) * 1.02;
        let inv_ulp = f64::from_bits(0x8320_0000_0000_0000u64.wrapping_sub(av.to_bits() & 0x7ff0_0000_0000_0000));
        let ulps = err * inv_ulp;
        if !(0.0..67_108_864.0).contains(&ulps) {
            return None;
        }
        // RANGE: ulps is finite and in [0, 2^26) (checked above).
        fast32::round(v, ulps as u64 + 2, mode)
    };
    Some(((finish(re, c_phi)?, finish(im, s)?), Status::flags(Flags::INEXACT)))
}

/// `cpowf` by the plain-`f64` tier, falling back to the `Dd` quick tier on a miss.
pub fn cpowf(x: f32, y: f32, c: f32, d: f32, mode: Rounding) -> Option<((f32, f32), Status)> {
    if let Some(r) = cpowf_quick(x, y, c, d, mode) {
        return Some(r);
    }
    let ([(re, er), (im, ei)], m) = parts(x.into(), y.into(), c.into(), d.into())?;
    Some(((round32(re, er, m, mode)?, round32(im, ei, m, mode)?), Status::flags(Flags::INEXACT)))
}

/// The `cpow` tiers for any format: `double` and `float`, `None` for the others.
#[inline(always)]
pub(crate) fn cpow_any<F: Float>(x: F, y: F, c: F, d: F, mode: Rounding) -> Option<((F, F), Status)> {
    let ((a, b), st) = match F::PREC {
        53 => {
            let w = |v: F| f64::from_bits(v.to_bits() as u64);
            let ((a, b), st) = cpow(w(x), w(y), w(c), w(d), mode)?;
            ((u128::from(a.to_bits()), u128::from(b.to_bits())), st)
        }
        24 => {
            let w = |v: F| f32::from_bits(v.to_bits() as u32);
            let ((a, b), st) = cpowf(w(x), w(y), w(c), w(d), mode)?;
            ((u128::from(a.to_bits()), u128::from(b.to_bits())), st)
        }
        _ => return None,
    };
    Some(((F::from_bits(a), F::from_bits(b)), st))
}

#[cfg(test)]
#[path = "complex_fast_pow_tests.rs"]
mod tests;
