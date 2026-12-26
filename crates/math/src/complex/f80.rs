//! Double-double first tier for x87 `long double` (`F80`, 64-bit significand) complex functions:
//! `csqrtl`, `clogl`, `cexpl`, and `cpowl` (spec §10.5, D-10.13).
//!
//! Each entry evaluates both parts in double-double arithmetic (~106 bits) with conservative error
//! bounds and tests both parts with Ziv's rounding test ([`wide_dd::decide`] /
//! [`wide_dd::decide_abs`]). Special values (zeros, infinities, NaNs, invalid encodings), exact
//! results, overflow/underflow boundaries, and undecided roundings return `None` so the caller
//! falls back unchanged to the 384-bit route and its ladder.

#![allow(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::unreadable_literal
)]

use crate::coeffs::tables as t;
use crate::complex::Res;
use crate::dd::{self, Dd};
use crate::exp_log;
use crate::float::{self, Float, Kind, Num};
use crate::status::Rounding;
use crate::trig;
use crate::wide_dd;

/// Conservative error factors in `f64`.
const E96: f64 = f64::from_bits(0x39f0_0000_0000_0000); // 2^-96
const E97: f64 = f64::from_bits(0x39e0_0000_0000_0000); // 2^-97
const E98: f64 = f64::from_bits(0x39d0_0000_0000_0000); // 2^-98
const E99: f64 = f64::from_bits(0x39c0_0000_0000_0000); // 2^-99
const E100: f64 = f64::from_bits(0x39b0_0000_0000_0000); // 2^-100
const E102: f64 = f64::from_bits(0x3990_0000_0000_0000); // 2^-102
const ARG_MAX: f64 = f64::from_bits(0x3e10_0000_0000_0000); // 2^-30
const W28: f64 = f64::from_bits(0x3ff0_0000_0100_0000); // 1 + 2^-28

/// `pi/2 = P0 + P1 + P2` within `2^-163`.
const HALF_PI: [f64; 3] = [
    f64::from_bits(0x3ff9_21fb_5444_2d18),
    f64::from_bits(0x3c91_a626_3314_5c07),
    f64::from_bits(0xb91f_1976_b7ed_8fbc),
];
/// `RN(2/pi)`.
const TWO_OVER_PI: f64 = f64::from_bits(0x3fe4_5f30_6dc9_c883);

// ------------------------------------------------------------------------------- csqrtl

/// `csqrtl(x + iy)` in double-double with Ziv rounding test on both components.
///
/// Scales `(x, y)` by `2^(-2k)` so `max(|x|, |y|) in [1, 4)`, computes
/// `r = sqrt(a^2 + b^2)`, `t = sqrt((r + a)/2)`, `o = b / (2t)` without cancellation, and scales
/// back by `2^k`. Exact roots and near-boundary values decline automatically in `wide_dd::decide`.
pub(super) fn f80_csqrt_dd<F: Float>(x: F, y: F, mode: Rounding) -> Option<Res<F>> {
    let (nx, ny) = (float::decode(x), float::decode(y));
    if nx.kind != Kind::Finite || ny.kind != Kind::Finite {
        return None;
    }
    let (mx, ex) = wide_dd::dd_of_f80_scaled(&Num { neg: false, ..nx })?;
    let (my, ey) = wide_dd::dd_of_f80_scaled(&Num { neg: false, ..ny })?;
    let emax = ex.max(ey);
    let k = emax.div_euclid(2);
    let (t_dd, t_scale, o_dd, o_scale) = if ex - ey > 400 {
        let a = mx.scale(dd::pow2(ex - 2 * k));
        let t = dd::sqrt(a);
        let o = my.div(t.scale(2.0));
        (t, k, o, ey - k)
    } else if ey - ex > 400 {
        let b_half = my.scale(dd::pow2(ey - 2 * k - 1));
        let t = dd::sqrt(b_half);
        (t, k, t, k)
    } else {
        let a = mx.scale(dd::pow2(ex - 2 * k));
        let b = my.scale(dd::pow2(ey - 2 * k));
        let r = dd::sqrt(a.sqr().add(b.sqr()));
        let t = dd::sqrt(r.add(a).scale(0.5));
        let o = b.div(t.scale(2.0));
        (t, k, o, k)
    };
    let (re_dd, re_scale, mut im_dd, im_scale) = if nx.neg {
        (o_dd, o_scale, t_dd, t_scale)
    } else {
        (t_dd, t_scale, o_dd, o_scale)
    };
    if ny.neg {
        im_dd = im_dd.neg();
    }
    let (re, st_r) = wide_dd::decide::<F>(re_dd, re_scale, 96, mode)?;
    let (im, st_i) = wide_dd::decide::<F>(im_dd, im_scale, 96, mode)?;
    Some(((re, im), st_r.and(st_i)))
}

// ------------------------------------------------------------------------------- clogl

/// Normalized 64-bit significand `s in [2^63, 2^64)` of a finite nonzero x87 `Num`.
#[inline]
fn f80_sig(n: &Num) -> Option<u64> {
    let sig = u64::try_from(n.sig).ok()?;
    if sig == 0 {
        return None;
    }
    Some(sig << sig.leading_zeros())
}

/// Real part `ln|z|` of `clog(x + iy)` for finite nonzero `nx, ny` as `(val, scale, abs_err)`.
/// Near `|z| = 1`, `a^2 + b^2 - 1` is computed exactly in integers so no cancellation occurs.
fn clog_real_f80_dd(nx: &Num, ny: &Num) -> Option<(Dd, i32, f64)> {
    let (mx, ex) = wide_dd::dd_of_f80_scaled(&Num { neg: false, ..*nx })?;
    let (my, ey) = wide_dd::dd_of_f80_scaled(&Num { neg: false, ..*ny })?;
    let sx = f80_sig(nx)?;
    let sy = f80_sig(ny)?;
    let (ma, ea, sa, mb, eb, sb) = if (ex, sx) >= (ey, sy) {
        (mx, ex, sx, my, ey, sy)
    } else {
        (my, ey, sy, mx, ex, sx)
    };
    // Check unit-circle neighbourhood: a^2 + b^2 in [0.75, 1.5) requires ea in {-1, 0}.
    if ea == 0 || ea == -1 {
        let a_hi = ma.hi * dd::pow2(ea);
        let b_hi = if eb >= -500 { mb.hi * dd::pow2(eb) } else { 0.0 };
        let s_est = a_hi * a_hi + b_hi * b_hi;
        if (0.75..1.5).contains(&s_est) {
            let a2 = u128::from(sa) * u128::from(sa);
            let b2 = u128::from(sb) * u128::from(sb);
            let w_dd = if ea == 0 {
                let a2_m1 = a2 - (1u128 << 126);
                if a2_m1 == 0 {
                    if eb < -400 {
                        // |a| == 1 and |b| < 2^-400: 0.5 * ln(1 + b^2) = 0.5 * b^2 * (1 + O(2^-800)).
                        let v = mb.sqr();
                        return Some((v, 2 * eb - 1, dd::abs(v.hi) * E99));
                    }
                    wide_dd::dd_of_u128(b2, 2 * eb - 126)
                } else {
                    let w_a = wide_dd::dd_of_u128(a2_m1, -126);
                    if eb >= -400 {
                        w_a.add(wide_dd::dd_of_u128(b2, 2 * eb - 126))
                    } else {
                        w_a
                    }
                }
            } else {
                // ea == -1: a^2 = a2 * 2^-128, 1 - a^2 = neg_part * 2^-128 with neg_part >= 2^65 - 1.
                let neg_part = 0u128.wrapping_sub(a2);
                let shift = -2 - 2 * eb;
                if shift < 128 {
                    let s_u = shift as u32;
                    let b2_main = b2 >> s_u;
                    let b2_frac = if s_u == 0 { 0 } else { b2 << (128 - s_u) };
                    let (w_neg, w_hi, w_lo) = if b2_main >= neg_part {
                        (false, b2_main - neg_part, b2_frac)
                    } else if b2_frac == 0 {
                        (true, neg_part - b2_main, 0)
                    } else {
                        (true, neg_part - b2_main - 1, b2_frac.wrapping_neg())
                    };
                    let (top128, w_exp) = if w_hi != 0 {
                        let lz = w_hi.leading_zeros();
                        let top = if lz == 0 { w_hi } else { (w_hi << lz) | (w_lo >> (128 - lz)) };
                        (top, -128 - lz as i32)
                    } else if w_lo != 0 {
                        let lz = w_lo.leading_zeros();
                        (w_lo << lz, -256 - lz as i32)
                    } else {
                        return None;
                    };
                    let mag = wide_dd::dd_of_u128(top128, w_exp);
                    if w_neg { mag.neg() } else { mag }
                } else {
                    let w_a = wide_dd::dd_of_u128(neg_part, -128).neg();
                    if eb >= -400 {
                        w_a.add(wide_dd::dd_of_u128(b2, 2 * eb - 126))
                    } else {
                        w_a
                    }
                }
            };
            let (ln_s, er_ln) = if dd::abs(w_dd.hi) <= 0.0078125 {
                let l = wide_dd::ln1p_series(w_dd);
                (l, dd::abs(l.hi) * E99)
            } else {
                let l = exp_log::log_dd(Dd::from(1.0).add(w_dd));
                (l, dd::abs(l.hi) * E99 + E102)
            };
            return Some((ln_s.scale(0.5), 0, 0.5 * er_ln));
        }
    }
    // Far from the unit circle: ln|z| = ea * ln(2) + 0.5 * ln(ma^2 + (mb * 2^(eb - ea))^2).
    let d = ea - eb;
    let s = if d <= 60 {
        let b_sc = mb.scale(dd::pow2(-d));
        ma.sqr().add(b_sc.sqr())
    } else {
        ma.sqr()
    };
    let half_lns = exp_log::log_dd(s).scale(0.5);
    let ea_ln2 = Dd::of(t::LN2).mul_f64(f64::from(ea));
    let re = ea_ln2.add(half_lns);
    let err = E96 * (dd::abs(ea_ln2.hi) + dd::abs(half_lns.hi) + 1.0);
    Some((re, 0, err))
}

/// Imaginary part `atan2(y, x)` of `clog(x + iy)` for finite nonzero `nx, ny` as
/// `(val, scale, abs_err)`.
fn clog_imag_f80_dd(nx: &Num, ny: &Num) -> Option<(Dd, i32, f64)> {
    let (mx, ex) = wide_dd::dd_of_f80_scaled(&Num { neg: false, ..*nx })?;
    let (my, ey) = wide_dd::dd_of_f80_scaled(&Num { neg: false, ..*ny })?;
    let diff = ey - ex;
    let (mut arg, scale, err) = if (-400..=400).contains(&diff) {
        let q = my.div(mx).scale(dd::pow2(diff));
        let th = trig::atan_dd(q);
        let a = if nx.neg { Dd::of(t::PI).sub(th) } else { th };
        (a, 0, dd::abs(a.hi) * E97)
    } else if diff < -400 {
        if nx.neg {
            let a = Dd::of(t::PI);
            (a, 0, dd::abs(a.hi) * E98)
        } else {
            let a = my.div(mx);
            (a, diff, dd::abs(a.hi) * E98)
        }
    } else {
        let a = Dd::of(t::PI_2);
        (a, 0, dd::abs(a.hi) * E98)
    };
    if ny.neg {
        arg = arg.neg();
    }
    Some((arg, scale, err))
}

/// `clogl(x + iy)` in double-double with Ziv rounding test on both components.
pub(super) fn f80_clog_dd<F: Float>(x: F, y: F, mode: Rounding) -> Option<Res<F>> {
    let (nx, ny) = (float::decode(x), float::decode(y));
    if nx.kind != Kind::Finite || ny.kind != Kind::Finite {
        return None;
    }
    let (re_dd, re_scale, re_err) = clog_real_f80_dd(&nx, &ny)?;
    let (im_dd, im_scale, im_err) = clog_imag_f80_dd(&nx, &ny)?;
    let (re, st_r) = wide_dd::decide_abs::<F>(re_dd, re_scale, re_err, mode)?;
    let (im, st_i) = wide_dd::decide_abs::<F>(im_dd, im_scale, im_err, mode)?;
    Some(((re, im), st_r.and(st_i)))
}

// ------------------------------------------------------------------------------- cexpl

/// `cexpl(x + iy) = e^x (cos y + i sin y)` in double-double with Ziv rounding test on both parts.
pub(super) fn f80_cexp_dd<F: Float>(x: F, y: F, mode: Rounding) -> Option<Res<F>> {
    let (nx, ny) = (float::decode(x), float::decode(y));
    if nx.kind != Kind::Finite || ny.kind != Kind::Finite {
        return None;
    }
    if nx.top() >= 14 {
        return None;
    }
    let (v, scale) = if nx.top() < -110 {
        (Dd::from(1.0), 0)
    } else {
        wide_dd::exp_dd(&nx)?
    };
    if ny.top() < -55 {
        // |y| < 2^-55: cos(y) = 1 + O(2^-111), sin(y) = y * (1 + O(2^-112)).
        let (my, ey) = wide_dd::dd_of_f80_scaled(&ny)?;
        let (re, st_r) = wide_dd::decide::<F>(v, scale, 96, mode)?;
        let (im, st_i) = wide_dd::decide::<F>(v.mul(my), scale + ey, 96, mode)?;
        return Some(((re, im), st_r.and(st_i)));
    }
    let ((sy, err_s), (cy, err_c)) = wide_dd::sin_cos_f80_dd(&ny)?;
    let a = dd::abs(v.hi);
    let re_dd = v.mul(cy);
    let im_dd = v.mul(sy);
    let eps_r = a * (err_c * 1.01 + dd::abs(cy.hi) * E98);
    let eps_i = a * (err_s * 1.01 + dd::abs(sy.hi) * E98);
    let (re, st_r) = wide_dd::decide_abs::<F>(re_dd, scale, eps_r, mode)?;
    let (im, st_i) = wide_dd::decide_abs::<F>(im_dd, scale, eps_i, mode)?;
    Some(((re, im), st_r.and(st_i)))
}

// ------------------------------------------------------------------------------- cpowl

/// `((sin phi, err_sin), (cos phi, err_cos))` for a double-double `phi` with `2^-900 <= |phi.hi| < 2^20`.
fn sin_cos_dd(phi: Dd) -> Option<((Dd, f64), (Dd, f64))> {
    let ap = dd::abs(phi.hi);
    if ap < f64::from_bits(0x07b0_0000_0000_0000) {
        // Below 2^-900: near f64 subnormal range, decline to accurate route.
        return None;
    }
    if ap < f64::from_bits(0x20b0_0000_0000_0000) {
        // 2^-900 <= |phi| < 2^-500: sin(phi) = phi and cos(phi) = 1 to > 1000 bits.
        return Some(((phi, ap * E99), (Dd::from(1.0), E99)));
    }
    let n = dd::nearest_int(phi.hi * TWO_OVER_PI);
    let ni = dd::to_i32(n);
    if ni == 0 {
        let u = phi.sqr().neg();
        let sr = phi.mul(dd::horner(u, &t::INV_ODD_FACT[..15], 9));
        let cr = dd::horner(u, &t::INV_EVEN_FACT[..15], 9);
        return Some(((sr, dd::abs(sr.hi) * E99), (cr, E99)));
    }
    let h = dd::two_prod(n, HALF_PI[0]);
    let g = dd::two_prod(n, HALF_PI[1]);
    let r = dd::two_sum(phi.hi, -h.hi)
        .add(Dd::from(-h.lo))
        .add(g.neg())
        .add_f64(-(n * HALF_PI[2]))
        .add_f64(phi.lo);
    let u = r.sqr().neg();
    let sr = r.mul(dd::horner(u, &t::INV_ODD_FACT[..15], 9));
    let cr = dd::horner(u, &t::INV_EVEN_FACT[..15], 9);
    Some(match ni & 3 {
        0 => ((sr, E98), (cr, E98)),
        1 => ((cr, E98), (sr.neg(), E98)),
        2 => ((sr.neg(), E98), (cr.neg(), E98)),
        _ => ((cr.neg(), E98), (sr, E98)),
    })
}

/// Convert a finite or zero x87 operand into `Dd` when `|v| < 2^30` (for `cpowl` exponent parts).
#[inline]
fn cpow_exp_part(n: &Num) -> Option<Dd> {
    match n.kind {
        Kind::Zero => Some(Dd::from(0.0)),
        Kind::Finite if n.top() < 30 => {
            if n.top() < -900 {
                return None;
            }
            wide_dd::dd_of_f80(n)
        }
        _ => None,
    }
}

/// `cpowl(x + iy, c + id) = exp((c + id) * clog(x + iy))` in double-double with conservative
/// error propagation and Ziv rounding test on both parts.
pub(super) fn f80_cpow_dd<F: Float>(x: F, y: F, c: F, d: F, mode: Rounding) -> Option<Res<F>> {
    let (nx, ny, nc, nd) = (float::decode(x), float::decode(y), float::decode(c), float::decode(d));
    if nx.kind != Kind::Finite || ny.kind != Kind::Finite {
        return None;
    }
    if nc.kind == Kind::Zero && nd.kind == Kind::Zero {
        return None;
    }
    let c_dd = cpow_exp_part(&nc)?;
    let d_dd = cpow_exp_part(&nd)?;
    let (lr, lr_scale, er) = clog_real_f80_dd(&nx, &ny)?;
    let (li, li_scale, ei) = clog_imag_f80_dd(&nx, &ny)?;
    if lr_scale != 0 || li_scale != 0 {
        return None;
    }
    let ac = dd::abs(c_dd.hi);
    let ad = dd::abs(d_dd.hi);
    let ar = dd::abs(lr.hi);
    let ai = dd::abs(li.hi);
    let e_dd = lr.mul(c_dd).sub(li.mul(d_dd));
    let phi_dd = lr.mul(d_dd).add(li.mul(c_dd));
    let ee = (ac * er + ad * ei + E100 * (ac * ar + ad * ai)) * 1.01;
    let ef = (ad * er + ac * ei + E100 * (ad * ar + ac * ai)) * 1.01;
    if !(ee <= ARG_MAX && ef <= ARG_MAX)
        || dd::abs(e_dd.hi) >= 11_500.0
        || dd::abs(phi_dd.hi) >= 1_048_576.0
    {
        return None;
    }
    let (v, scale) = wide_dd::exp_dd_wide(e_dd)?;
    let ((s_phi, es), (c_phi, ec)) = sin_cos_dd(phi_dd)?;
    let a = dd::abs(v.hi);
    let re_dd = v.mul(c_phi);
    let im_dd = v.mul(s_phi);
    let eps_r = a * ((E98 + ee) * dd::abs(c_phi.hi) + (ec + ef)) * W28;
    let eps_i = a * ((E98 + ee) * dd::abs(s_phi.hi) + (es + ef)) * W28;
    let (re, st_r) = wide_dd::decide_abs::<F>(re_dd, scale, eps_r, mode)?;
    let (im, st_i) = wide_dd::decide_abs::<F>(im_dd, scale, eps_i, mode)?;
    Some(((re, im), st_r.and(st_i)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use super::*;
    use crate::complex::{cexp, cexp_route, clog, clog_route, cpow, cpow_route, csqrt, csqrt_route};
    use crate::float::F80;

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
        let s = sig | (1u64 << 63);
        let eb = (top + 16383) as u128;
        let sign = if neg { 1u128 << 79 } else { 0 };
        F80(sign | (eb << 64) | u128::from(s))
    }

    fn same(a: Res<F80>, b: Res<F80>) -> bool {
        a.0 .0.to_bits() == b.0 .0.to_bits()
            && a.0 .1.to_bits() == b.0 .1.to_bits()
            && a.1 == b.1
    }

    /// Spec §10.5 (D-10.13): `csqrtl` double-double tier matches `csqrt_route` bit-for-bit
    /// (both components and `Status`) across all four rounding modes, exact roots, extreme
    /// ratios, huge/tiny exponents, special values, and random quadrants.
    #[test]
    fn f80_csqrt_matches_route_all_modes() {
        let edges = [
            (f80(3.0), f80(4.0)),
            (f80(-3.0), f80(4.0)),
            (f80(3.0), f80(-4.0)),
            (f80(-3.0), f80(-4.0)),
            (f80(5.0), f80(12.0)),
            (f80(0.0), f80(0.0)),
            (f80(-0.0), f80(-0.0)),
            (f80(4.0), f80(0.0)),
            (f80(-4.0), f80(-0.0)),
            (f80(0.0), f80(2.0)),
            (f80(0.0), f80(-2.0)),
            (f80(f64::INFINITY), f80(1.0)),
            (f80(f64::NEG_INFINITY), f80(-1.0)),
            (f80(1.0), f80(f64::INFINITY)),
            (f80(f64::NAN), f80(1.0)),
            (F80(1), F80(3)), // subnormals
            (F80(0x3fffu128 << 64), f80(1.0)), // invalid x87 unnormal
            (f80_raw(false, 9u64 << 60, 3), f80_raw(false, 1u64 << 63, -500)), // exact sqrt + tiny y
            (f80_raw(true, 9u64 << 60, 3), f80_raw(true, 1u64 << 63, -500)),
            (f80_raw(false, 1u64 << 63, -500), f80_raw(false, 1u64 << 63, 1)), // tiny x + exact sqrt(y/2)
            (f80_raw(false, (1u64 << 63) | 7, 16380), f80_raw(true, (1u64 << 63) | 9, 16380)),
            (f80_raw(true, (1u64 << 63) | 7, -16380), f80_raw(false, (1u64 << 63) | 9, -16380)),
            (f80_raw(false, (1u64 << 63) | 3, 16000), f80_raw(false, (1u64 << 63) | 5, -16000)),
        ];
        for (x, y) in edges {
            for m in MODES {
                assert!(same(csqrt(x, y, m), csqrt_route(x, y, m)), "csqrt({x:?}, {y:?}) {m:?}");
            }
        }
        let mut g = Rng(0x243f_6a88_85a3_08d3);
        let mut decided = 0usize;
        let mut total = 0usize;
        let exps = [-16000, -1000, -50, -2, -1, 0, 1, 2, 50, 1000, 16000];
        for _ in 0..400 {
            let ex = exps[(g.next() as usize) % exps.len()];
            let ey = exps[(g.next() as usize) % exps.len()];
            let x = f80_raw(g.next() & 1 != 0, g.next(), ex);
            let y = f80_raw(g.next() & 1 != 0, g.next(), ey);
            for m in MODES {
                total += 1;
                if f80_csqrt_dd(x, y, m).is_some() {
                    decided += 1;
                }
                assert!(same(csqrt(x, y, m), csqrt_route(x, y, m)), "csqrt({x:?}, {y:?}) {m:?}");
            }
        }
        assert!(decided * 100 >= total * 95, "csqrtl decided {decided}/{total}");
    }

    /// Spec §10.5 (D-10.13): `clogl` double-double tier matches `clog_route` bit-for-bit across
    /// all four rounding modes, unit-circle cancellation, extreme ratios, huge/tiny exponents,
    /// special values, and random quadrants.
    #[test]
    fn f80_clog_matches_route_all_modes() {
        let edges = [
            (f80(1.0), f80(0.0)),
            (f80(-1.0), f80(0.0)),
            (f80(-1.0), f80(-0.0)),
            (f80(0.0), f80(1.0)),
            (f80(0.0), f80(-1.0)),
            (f80(0.0), f80(0.0)),
            (f80(0.6), f80(0.8)), // near unit circle
            (f80(-0.6), f80(0.8)),
            (f80(0.6), f80(-0.8)),
            (f80(-0.6), f80(-0.8)),
            (f80(1.0), f80(1e-20)), // ea == 0, a == 1 exactly
            (f80(1.0), f80_raw(false, 1u64 << 63, -500)),
            (f80_raw(false, (1u64 << 63) | 1, 0), f80_raw(false, 1u64 << 63, -80)), // ea == 0, a > 1
            (f80_raw(false, u64::MAX, -1), f80_raw(false, 1u64 << 63, -32)), // ea == -1, near unit circle
            (f80_raw(false, u64::MAX, -1), f80_raw(false, 1u64 << 63, -80)), // ea == -1, shift >= 128
            (f80_raw(false, u64::MAX, -1), f80_raw(false, 1u64 << 63, -500)),
            (f80_raw(false, 0xb504_f333_f9de_6484, -1), f80_raw(false, 0xb504_f333_f9de_6485, -1)), // ~1/sqrt(2), close to unit circle
            (f80(f64::INFINITY), f80(1.0)),
            (f80(f64::NAN), f80(1.0)),
            (F80(1), F80(5)),
            (f80_raw(false, (1u64 << 63) | 13, 16000), f80_raw(false, (1u64 << 63) | 17, -16000)),
            (f80_raw(true, (1u64 << 63) | 13, 16000), f80_raw(false, (1u64 << 63) | 17, -16000)),
            (f80_raw(false, (1u64 << 63) | 13, -16000), f80_raw(true, (1u64 << 63) | 17, 16000)),
        ];
        for (x, y) in edges {
            for m in MODES {
                assert!(same(clog(x, y, m), clog_route(x, y, m)), "clog({x:?}, {y:?}) {m:?}");
            }
        }
        let mut g = Rng(0x1319_8a2e_0370_7344);
        let mut decided = 0usize;
        let mut total = 0usize;
        let exps = [-16000, -500, -10, -2, -1, 0, 1, 2, 10, 500, 16000];
        for _ in 0..400 {
            let ex = exps[(g.next() as usize) % exps.len()];
            let ey = exps[(g.next() as usize) % exps.len()];
            let x = f80_raw(g.next() & 1 != 0, g.next(), ex);
            let y = f80_raw(g.next() & 1 != 0, g.next(), ey);
            for m in MODES {
                total += 1;
                if f80_clog_dd(x, y, m).is_some() {
                    decided += 1;
                }
                assert!(same(clog(x, y, m), clog_route(x, y, m)), "clog({x:?}, {y:?}) {m:?}");
            }
        }
        assert!(decided * 100 >= total * 95, "clogl decided {decided}/{total}");
    }

    /// Spec §10.5 (D-10.13): `cexpl` double-double tier matches `cexp_route` bit-for-bit across
    /// all four rounding modes, small/large imaginary arguments, overflow/underflow edges,
    /// special values, and random quadrants.
    #[test]
    fn f80_cexp_matches_route_all_modes() {
        let edges = [
            (f80(0.0), f80(0.0)),
            (f80(1.0), f80(0.0)),
            (f80(0.0), f80(1.0)),
            (f80(1.0), f80(1.0)),
            (f80(-1.0), f80(core::f64::consts::FRAC_PI_2)),
            (f80(11350.0), f80(1.25)),
            (f80(11360.0), f80(1.25)), // overflow
            (f80(-11350.0), f80(-2.5)),
            (f80(-11400.0), f80(-2.5)), // underflow
            (f80(2.5), f80(1e20)), // Payne-Hanek
            (f80(-2.5), f80_raw(false, (1u64 << 63) | 99, 10000)),
            (f80_raw(false, (1u64 << 63) | 3, -120), f80_raw(false, (1u64 << 63) | 5, -60)),
            (f80_raw(false, (1u64 << 63) | 3, -120), f80(0.7)),
            (f80(0.5), f80_raw(true, (1u64 << 63) | 7, -60)),
            (f80(0.5), f80_raw(true, (1u64 << 63) | 7, -600)),
            (f80(f64::INFINITY), f80(1.0)),
            (f80(f64::NEG_INFINITY), f80(1.0)),
            (f80(1.0), f80(f64::INFINITY)),
            (f80(f64::NAN), f80(0.0)),
        ];
        for (x, y) in edges {
            for m in MODES {
                assert!(same(cexp(x, y, m), cexp_route(x, y, m)), "cexp({x:?}, {y:?}) {m:?}");
            }
        }
        let mut g = Rng(0xa409_3822_299f_31d0);
        let mut decided = 0usize;
        let mut total = 0usize;
        let x_exps = [-120, -20, -2, 0, 2, 5, 10, 12];
        let y_exps = [-60, -10, -1, 0, 5, 12, 30, 1000, 10000];
        for _ in 0..400 {
            let ex = x_exps[(g.next() as usize) % x_exps.len()];
            let ey = y_exps[(g.next() as usize) % y_exps.len()];
            let x = f80_raw(g.next() & 1 != 0, g.next(), ex);
            let y = f80_raw(g.next() & 1 != 0, g.next(), ey);
            for m in MODES {
                total += 1;
                if f80_cexp_dd(x, y, m).is_some() {
                    decided += 1;
                }
                assert!(same(cexp(x, y, m), cexp_route(x, y, m)), "cexp({x:?}, {y:?}) {m:?}");
            }
        }
        assert!(decided * 100 >= total * 95, "cexpl decided {decided}/{total}");
    }

    /// Spec §10.5 (D-10.13): `cpowl` double-double tier matches `cpow_route` bit-for-bit across
    /// all four rounding modes, exact Gaussian integer powers, unit-circle bases, real/imaginary
    /// exponents, special values, and random inputs.
    #[test]
    fn f80_cpow_matches_route_all_modes() {
        let edges = [
            (f80(1.0), f80(1.0), f80(2.0), f80(0.0)), // exact 2i
            (f80(1.0), f80(1.0), f80(-2.0), f80(0.0)), // exact -0.5i
            (f80(3.0), f80(4.0), f80(2.0), f80(0.0)), // exact -7 + 24i
            (f80(3.0), f80(4.0), f80(1.5), f80(0.0)), // exact 2 + 11i
            (f80(0.6), f80(0.8), f80(1.5), f80(-0.75)), // unit circle base
            (f80(-0.6), f80(-0.8), f80(0.0), f80(2.5)), // pure imaginary exponent
            (f80(2.0), f80(3.0), f80(0.0), f80(0.0)), // z^0 = 1
            (f80(0.0), f80(0.0), f80(1.0), f80(0.0)),
            (f80(f64::INFINITY), f80(1.0), f80(1.0), f80(1.0)),
            (f80(f64::NAN), f80(1.0), f80(1.0), f80(1.0)),
            (f80(10.0), f80(20.0), f80(5000.0), f80(0.0)), // overflow
            (f80(10.0), f80(20.0), f80(-5000.0), f80(0.0)), // underflow
            (f80_raw(false, (1u64 << 63) | 5, 500), f80_raw(true, (1u64 << 63) | 7, 499), f80(0.5), f80(-0.25)),
        ];
        for (x, y, c, d) in edges {
            for m in MODES {
                assert!(
                    same(cpow(x, y, c, d, m), cpow_route(x, y, c, d, m)),
                    "cpow(({x:?}, {y:?}), ({c:?}, {d:?})) {m:?}"
                );
            }
        }
        let mut g = Rng(0x082e_fa98_ec4e_6c89);
        let mut decided = 0usize;
        let mut total = 0usize;
        let z_exps = [-50, -2, -1, 0, 1, 2, 50];
        let w_exps = [-10, -2, 0, 1, 3, 6];
        for _ in 0..350 {
            let ex = z_exps[(g.next() as usize) % z_exps.len()];
            let ey = z_exps[(g.next() as usize) % z_exps.len()];
            let ec = w_exps[(g.next() as usize) % w_exps.len()];
            let ed = w_exps[(g.next() as usize) % w_exps.len()];
            let x = f80_raw(g.next() & 1 != 0, g.next(), ex);
            let y = f80_raw(g.next() & 1 != 0, g.next(), ey);
            let c = f80_raw(g.next() & 1 != 0, g.next(), ec);
            let d = f80_raw(g.next() & 1 != 0, g.next(), ed);
            for m in MODES {
                total += 1;
                if f80_cpow_dd(x, y, c, d, m).is_some() {
                    decided += 1;
                }
                assert!(
                    same(cpow(x, y, c, d, m), cpow_route(x, y, c, d, m)),
                    "cpow(({x:?}, {y:?}), ({c:?}, {d:?})) {m:?}"
                );
            }
        }
        assert!(decided * 100 >= total * 95, "cpowl decided {decided}/{total}");
    }
}
