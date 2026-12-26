//! Double-double first tier for x87 `long double` (`F80`, 64-bit significand) Bessel functions
//! `j0`, `j1`, `y0`, `y1`, `jn`, and `yn` (spec §10.3, D-10.13).
//!
//! * Orders 0 and 1 (`x > 0`):
//!   - `x < 2^-34` (`J0`, `J1`) and `x < 2^-55` (`Y0`, `Y1`): closed-form leading terms.
//!   - `x < 8`: power series in `z = x^2 / 4` using precomputed double-double reciprocals and
//!     harmonic numbers (zero divisions in the loop).
//!   - `8 <= x < 64`: Chebyshev expansions of the non-oscillatory Hankel amplitude-phase
//!     envelopes `P_nu(1/t)` and `Q_nu(1/t)/t` on `[8, 16)` and `[16, 64)` combined with
//!     exact double-double `(sin x, cos x)`.
//!   - `x >= 64`: Hankel asymptotic expansion reusing `coeffs::tables::HANKEL_P` and `HANKEL_Q`
//!     (first omitted term `k = 30` is `< 2^-108.8` at `x = 64`), scaled as `x = m * 4^k` so
//!     intermediates stay normal up to `x = 2^16383`.
//! * Orders `|n| >= 2` (`2 <= |n| <= 4096`): double-double forward recurrence with Casoratian
//!   error propagation and modulus tightening (`yn`, and `jn` for `n <= x`), Miller backward
//!   recurrence with Gautschi's relative error bound (`jn` for `n > x`), and power series for
//!   `x^2 <= n + 1`.
//!
//! Every result goes through Ziv's rounding test ([`crate::wide_dd::decide`] /
//! [`crate::wide_dd::decide_abs`]); near zeros or whenever the error bound cannot decide rounding,
//! `None` sends the caller to the 384-bit / 768-bit accurate path unchanged.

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

use core::cmp::Ordering;

use crate::coeffs::tables as t;
use crate::dd::{self, Dd};
use crate::elem;
use crate::float::{self, Exact, Float, Kind, Num};
use crate::status::{Rounding, Status};
use crate::wide::near_one;
use crate::wide_dd;

use super::f80::{clenshaw, sin_cos_f80_dd};
use super::f80_tables as ft;

/// Conservative error constants in `f64`.
const E92: f64 = f64::from_bits(0x3a30_0000_0000_0000);
const E94: f64 = f64::from_bits(0x3a10_0000_0000_0000);
const E96: f64 = f64::from_bits(0x39f0_0000_0000_0000);
const E100: f64 = f64::from_bits(0x39b0_0000_0000_0000);
const E102: f64 = f64::from_bits(0x3990_0000_0000_0000);
const E103: f64 = f64::from_bits(0x3980_0000_0000_0000);
const E106: f64 = f64::from_bits(0x3950_0000_0000_0000);
const E107: f64 = f64::from_bits(0x3940_0000_0000_0000);
const E108: f64 = f64::from_bits(0x3930_0000_0000_0000);
const E110: f64 = f64::from_bits(0x3910_0000_0000_0000);
const E20: f64 = f64::from_bits(0x3eb0_0000_0000_0000);
const LIM: f64 = f64::from_bits(0x7bf0_0000_0000_0000); // 2^960
const JFLOOR: f64 = f64::from_bits(0x03f0_0000_0000_0000); // 2^-960
const P400: f64 = f64::from_bits(0x58f0_0000_0000_0000); // 2^400
const P500: f64 = f64::from_bits(0x5f30_0000_0000_0000); // 2^500
const M500: f64 = f64::from_bits(0x20b0_0000_0000_0000); // 2^-500
const U_STEP: f64 = E100;
const U_BACK: f64 = f64::from_bits(0x39c0_0000_0000_0000); // 2^-99
const PI_2_UP: f64 = core::f64::consts::FRAC_PI_2 * 1.000_001;
const SLK: f64 = 1.001;
const MAX_STEPS: u64 = 4096;

/// `(val, scale, abs_err_before_scale)`.
type Approx = (Dd, i32, f64);

/// Power series for `(J_nu(x), Y_nu(x))` on `0 < x < 8.0` (`nu` is 0 or 1).
fn series01(nu: usize, an: &Num, ax: Dd, want_y: bool) -> Option<(Approx, Approx)> {
    let z = ax.sqr().scale(0.25);
    let mut sj = Dd::from(1.0);
    let mut sy = if nu == 0 { Dd::from(0.0) } else { Dd::of(ft::BESSEL_H_PAIR[0]) };
    let mut term = Dd::from(1.0);
    let mut tmax = 1.0f64;
    let mut converged = false;
    for k in 1..=ft::BESSEL_INV_K2.len() {
        let inv = if nu == 0 { Dd::of(ft::BESSEL_INV_K2[k - 1]) } else { Dd::of(ft::BESSEL_INV_KK1[k - 1]) };
        term = term.mul(z).mul(inv).neg();
        let at = dd::abs(term.hi);
        if at > tmax {
            tmax = at;
        }
        sj = sj.add(term);
        if want_y {
            let hk = if nu == 0 { Dd::of(ft::BESSEL_H[k - 1]) } else { Dd::of(ft::BESSEL_H_PAIR[k]) };
            sy = sy.add(term.mul(hk));
        }
        let denom = if nu == 0 { (k * k) as f64 } else { (k * (k + 1)) as f64 };
        if denom > z.hi && at < tmax * E106 {
            converged = true;
            break;
        }
    }
    if !converged {
        return None;
    }
    let two_pi = Dd::of(t::TWO_OVER_PI_DD);
    if nu == 0 {
        let j0 = sj;
        let ej = tmax * E96;
        if !want_y {
            return Some(((j0, 0, ej), (Dd::from(0.0), 0, 0.0)));
        }
        let ln_x2_g = wide_dd::ln_kernel(an.sig, an.exp - 1).add(Dd::of(ft::EULER_DD));
        let y0 = two_pi.mul(ln_x2_g.mul(j0).sub(sy));
        let ey = (dd::abs(ln_x2_g.hi) * tmax + tmax * 5.0 + dd::abs(y0.hi)) * E94;
        Some(((j0, 0, ej), (y0, 0, ey)))
    } else {
        let half_x = ax.scale(0.5);
        let j1 = half_x.mul(sj);
        let ej = half_x.hi * tmax * E96;
        if !want_y {
            return Some(((j1, 0, ej), (Dd::from(0.0), 0, 0.0)));
        }
        let ln_x2_g = wide_dd::ln_kernel(an.sig, an.exp - 1).add(Dd::of(ft::EULER_DD));
        let inv_term = two_pi.div(ax).neg();
        let y1 = inv_term.add(two_pi.mul(ln_x2_g.mul(j1).sub(half_x.mul(sy))));
        let ey = (dd::abs(inv_term.hi) + dd::abs(ln_x2_g.hi) * half_x.hi * tmax + half_x.hi * tmax * 5.0 + dd::abs(y1.hi)) * E94;
        Some(((j1, 0, ej), (y1, 0, ey)))
    }
}

/// Phase-amplitude evaluation for `(J_nu(x), Y_nu(x))` on `8.0 <= x < 64.0`.
fn mid01(nu: usize, an: &Num, ax: Dd) -> Option<(Approx, Approx)> {
    let inv_x = Dd::from(1.0).div(ax);
    let (p, q) = if ax.hi < 16.0 {
        let u = inv_x.scale(32.0).add_f64(-3.0);
        if nu == 0 {
            (
                clenshaw(u, &ft::BESSEL_P0_8_16_DD, &ft::BESSEL_P0_8_16_F64),
                clenshaw(u, &ft::BESSEL_Q0_8_16_DD, &ft::BESSEL_Q0_8_16_F64).mul(inv_x),
            )
        } else {
            (
                clenshaw(u, &ft::BESSEL_P1_8_16_DD, &ft::BESSEL_P1_8_16_F64),
                clenshaw(u, &ft::BESSEL_Q1_8_16_DD, &ft::BESSEL_Q1_8_16_F64).mul(inv_x),
            )
        }
    } else {
        let u = inv_x.add_f64(-ft::MID_16_64).mul(Dd::of(ft::INV_HALF_16_64_DD));
        if nu == 0 {
            (
                clenshaw(u, &ft::BESSEL_P0_16_64_DD, &ft::BESSEL_P0_16_64_F64),
                clenshaw(u, &ft::BESSEL_Q0_16_64_DD, &ft::BESSEL_Q0_16_64_F64).mul(inv_x),
            )
        } else {
            (
                clenshaw(u, &ft::BESSEL_P1_16_64_DD, &ft::BESSEL_P1_16_64_F64),
                clenshaw(u, &ft::BESSEL_Q1_16_64_DD, &ft::BESSEL_Q1_16_64_F64).mul(inv_x),
            )
        }
    };
    let (s, c) = sin_cos_f80_dd(an)?;
    let h = Dd::of(t::SQRT_HALF_DD);
    let (sc, cc) = if nu == 0 { (s.sub(c).mul(h), c.add(s).mul(h)) } else { (s.add(c).mul(h).neg(), s.sub(c).mul(h)) };
    let amp = dd::sqrt(Dd::of(t::TWO_OVER_PI_DD).mul(inv_x));
    let j = amp.mul(p.mul(cc).sub(q.mul(sc)));
    let y = amp.mul(p.mul(sc).add(q.mul(cc)));
    let eps = amp.hi * E92;
    Some(((j, 0, eps), (y, 0, eps)))
}

/// Hankel asymptotic expansion for `(J_nu(x), Y_nu(x))` on `x >= 64.0` (up to `2^16383`).
fn hankel01(nu: usize, an: &Num) -> Option<(Approx, Approx)> {
    let (m1, top) = wide_dd::dd_of_f80_scaled(an)?;
    let k = top >> 1;
    let m = if top - 2 * k != 0 { m1.scale(2.0) } else { m1 }; // in [1, 4)
    let inv_m = Dd::from(1.0).div(m);
    let r = if k <= 400 { inv_m.scale(dd::pow2(-2 * k)) } else { Dd::from(0.0) };
    let w = if k <= 200 { r.sqr() } else { Dd::from(0.0) };
    let p = dd::horner(w, &t::HANKEL_P[nu], 6);
    let q = dd::horner(w, &t::HANKEL_Q[nu], 6).mul(r);
    let (s, c) = sin_cos_f80_dd(an)?;
    let h = Dd::of(t::SQRT_HALF_DD);
    let (sc, cc) = if nu == 0 { (s.sub(c).mul(h), c.add(s).mul(h)) } else { (s.add(c).mul(h).neg(), s.sub(c).mul(h)) };
    let amp_m = dd::sqrt(Dd::of(t::TWO_OVER_PI_DD).mul(inv_m));
    let j = amp_m.mul(p.mul(cc).sub(q.mul(sc)));
    let y = amp_m.mul(p.mul(sc).add(q.mul(cc)));
    let eps = amp_m.hi * E92;
    Some(((j, -k, eps), (y, -k, eps)))
}

/// `(J_nu(|x|), Y_nu(|x|))` for any finite positive `an` with `|x| >= 2^-900` (unscaled `scale = 0`
/// for `|x| < 64`, scaled `scale = -k` for `|x| >= 64`).
fn eval01(nu: usize, an: &Num, want_y: bool) -> Option<(Approx, Approx)> {
    let top = an.top();
    if top >= 6 {
        return hankel01(nu, an);
    }
    let ax = wide_dd::dd_of_f80(an)?;
    if top < 3 {
        series01(nu, an, ax, want_y)
    } else {
        mid01(nu, an, ax)
    }
}

/// `j0l(x)` in double-double with Ziv rounding test (`F` is x87 `F80`).
pub(super) fn f80_j0_dd<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    let n = float::decode(x);
    if n.kind != Kind::Finite {
        return None;
    }
    if n.top() < -34 {
        return Some(near_one(false, false, mode));
    }
    let an = Num { neg: false, ..n };
    let ((j, s, eps), _) = eval01(0, &an, false)?;
    wide_dd::decide_abs::<F>(j, s, eps, mode)
}

/// `j1l(x)` in double-double with Ziv rounding test (`F` is x87 `F80`).
pub(super) fn f80_j1_dd<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    let n = float::decode(x);
    if n.kind != Kind::Finite {
        return None;
    }
    let top = n.top();
    if top < -34 {
        if top < -16380 {
            return None;
        }
        let sig = u64::try_from(n.sig).ok()?;
        let lz = sig.leading_zeros() as i32;
        let s64 = sig << lz;
        let e = n.exp - lz;
        // J1(x) = (x/2)(1 - x^2/8 + ...): strictly inside |x|/2 by < 2^-70 relative.
        let (r, flags) = float::round::<F>(Exact { neg: n.neg, sig: (u128::from(s64) << 64) - 1, exp: e - 65, sticky: true }, mode);
        return Some((r, float::range_errno(r, Status::flags(flags))));
    }
    let an = Num { neg: false, ..n };
    let ((j, s, eps), _) = eval01(1, &an, false)?;
    let j = if n.neg { j.neg() } else { j };
    wide_dd::decide_abs::<F>(j, s, eps, mode)
}

/// `y0l(x)` in double-double with Ziv rounding test (`F` is x87 `F80`).
pub(super) fn f80_y0_dd<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    let n = float::decode(x);
    if n.kind != Kind::Finite || n.neg {
        return None;
    }
    if n.top() < -55 {
        let ln_x2 = wide_dd::ln_kernel(n.sig, n.exp - 1);
        let v = Dd::of(t::TWO_OVER_PI_DD).mul(ln_x2.add(Dd::of(ft::EULER_DD)));
        return wide_dd::decide::<F>(v, 0, 96, mode);
    }
    let (_, (y, s, eps)) = eval01(0, &n, true)?;
    wide_dd::decide_abs::<F>(y, s, eps, mode)
}

/// `y1l(x)` in double-double with Ziv rounding test (`F` is x87 `F80`).
pub(super) fn f80_y1_dd<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    let n = float::decode(x);
    if n.kind != Kind::Finite || n.neg {
        return None;
    }
    let top = n.top();
    if top < -55 {
        if top <= -16382 {
            return None;
        }
        let (m, e) = wide_dd::dd_of_f80_scaled(&n)?;
        let v = Dd::of(t::TWO_OVER_PI_DD).div(m).neg();
        return wide_dd::decide::<F>(v, -e, 96, mode);
    }
    let (_, (y, s, eps)) = eval01(1, &n, true)?;
    wide_dd::decide_abs::<F>(y, s, eps, mode)
}

// ----------------------------------------------------------------------------- jn / yn (|n| >= 2)

/// Unscaled `(val, eps)` from `eval01` (valid for `|x| in [2^-900, 2^500]`).
fn unscale((v, s, eps): Approx) -> (Dd, f64) {
    if s == 0 {
        (v, eps)
    } else {
        let sc = dd::pow2(s);
        (v.scale(sc), eps * sc)
    }
}

/// `[J0, J1, Y0, Y1]` at positive `an` (`top in -900..=500`) as unscaled `(Dd, eps)`.
fn base01(an: &Num) -> Option<[(Dd, f64); 4]> {
    let (j0, y0) = eval01(0, an, true)?;
    let (j1, y1) = eval01(1, an, true)?;
    Some([unscale(j0), unscale(j1), unscale(y0), unscale(y1)])
}

struct Fwd {
    f: Dd,
    s: f64,
    sj: f64,
    jb: f64,
}

/// Forward recurrence `f_{k+1} = (2k/x)*f_k - f_{k-1}` from `f0, f1` to index `m >= 2`.
fn forward_dd(xf: f64, r: Dd, f0: (Dd, f64), f1: (Dd, f64), m: u64) -> Option<Fwd> {
    let h = 0.5 * xf;
    let jb = |u: f64| u.clamp(JFLOOR, 1.0);
    let mut tk = h;
    let (mut a, mut b) = (f0.0, f1.0);
    let mut s = f0.1 + f1.1;
    let mut sj = f1.1 + f0.1 * jb(tk);
    for k in 1..m {
        let p = b.mul_f64((2 * k) as f64).mul(r);
        if !matches!(dd::abs(p.hi).partial_cmp(&LIM), Some(Ordering::Less | Ordering::Equal)) {
            return None;
        }
        let c = p.sub(a);
        let rho = U_STEP * (dd::abs(p.hi) + dd::abs(c.hi));
        s += rho;
        sj += rho * jb(tk);
        tk = tk * h / (k + 1) as f64;
        a = b;
        b = c;
    }
    Some(Fwd { f: b, s, sj, jb: jb(tk) })
}

fn cas(xf: f64, w: &Fwd, ym: f64) -> f64 {
    PI_2_UP * xf * (ym * w.sj + (ym + w.jb) * w.jb * w.s) * SLK
}

fn ybound(xf: f64, w: &Fwd) -> Option<f64> {
    let beta = PI_2_UP * xf * (w.sj + w.jb * w.s) * SLK;
    if !matches!(beta.partial_cmp(&E20), Some(Ordering::Less | Ordering::Equal)) {
        return None;
    }
    Some(cas(xf, w, dd::abs(w.f.hi) * SLK) * 1.000_002)
}

fn tight(xf: f64, wj: &Fwd, wy: &Fwd, ej: f64, ey: f64) -> (f64, f64) {
    let (aj, ay) = (dd::abs(wj.f.hi) * SLK, dd::abs(wy.f.hi) * SLK);
    let m0 = ay + ey + (aj + ej).min(wj.jb);
    let c = PI_2_UP * xf * (wj.s + wy.s) * SLK;
    let a = aj + ay;
    let u = 4.0 * c * a;
    if c * m0 > 0.25 || u > 0.5 || u.is_nan() || m0.is_nan() {
        return (ej, ey);
    }
    let mb = a * (1.0 + u) * SLK;
    let k = PI_2_UP * xf * mb * mb * SLK;
    (ej.min(k * wj.s), ey.min(k * wy.s))
}

fn miller_dd(xf: f64, r: Dd, n: u64, m: u64) -> Option<(Dd, i32, f64)> {
    let q = |j: u64| xf / ((2 * j) as f64 - xf);
    let span = (n - m) as f64;
    let (mut p, mut top, mut qj) = (1.0f64, n, q(n));
    loop {
        let qn = q(top + 1);
        p *= qj * qn;
        if p * SLK * span <= E110 {
            break;
        }
        top += 1;
        if top - m > MAX_STEPS {
            return None;
        }
        qj = qn;
    }
    let (mut a, mut b) = (Dd::from(0.0), Dd::from(1.0));
    let (mut scale, mut vn, mut sn) = (0i32, b, 0i32);
    let mut k = top;
    while k > m {
        let c = b.mul_f64((2 * k) as f64).mul(r).sub(a);
        a = b;
        b = c;
        k -= 1;
        if dd::abs(b.hi) > P400 {
            a = a.scale(M500);
            b = b.scale(M500);
            scale += 500;
        }
        if k == n {
            vn = b;
            sn = scale;
        }
    }
    let rel = 1.01 * (span * (top + 1 - m) as f64 * U_BACK + span * p * SLK) + E102;
    Some((vn.div(b), sn - scale, rel))
}

/// Power series for `J_n(x)` when `x^2 <= n + 1` (`n >= 2`).
fn jn_series_dd(n: u64, ax: Dd) -> (Dd, f64, i32) {
    let h = ax.scale(0.5);
    let he = ((h.hi.to_bits() >> 52) & 0x7ff) as i32 - 1023;
    let hm = h.scale(dd::pow2(-he));
    let (mut num, mut den, mut e) = (Dd::from(1.0), Dd::from(1.0), he * n as i32);
    for k in 1..=n {
        num = num.mul(hm);
        den = den.mul_f64(k as f64);
        if num.hi > P500 {
            num = num.scale(M500);
            e += 500;
        }
        if den.hi > P500 {
            den = den.scale(M500);
            e -= 500;
        }
    }
    let zf = ax.hi * ax.hi * 0.25;
    let (mut tk, mut kk) = (1.0f64, 0u64);
    loop {
        let nt = tk * zf / ((kk + 1) * (n + kk + 1)) as f64;
        if nt < E108 {
            break;
        }
        tk = nt;
        kk += 1;
    }
    let z = ax.sqr().scale(0.25);
    let mut s = Dd::from(1.0);
    for k in (1..=kk).rev() {
        s = Dd::from(1.0).sub(z.mul(s).div(Dd::from((k * (n + k)) as f64)));
    }
    let y = num.div(den).mul(s);
    let rel = (2 * n + 3) as f64 * E103 + (kk as f64 * E100 + E107) * 1.34;
    (y, dd::abs(y.hi) * rel * SLK, e)
}

/// `jnl(n, x)` in double-double with Ziv rounding test (`F` is x87 `F80`).
pub(super) fn f80_jn_dd<F: Float>(n: i32, x: F, mode: Rounding) -> Option<(F, Status)> {
    let m = u64::from(n.unsigned_abs());
    let flip = m % 2 == 1 && n < 0;
    match m {
        0 => return f80_j0_dd(x, mode),
        1 => {
            let x_adj = if flip { float::with_sign(x, !float::decode(x).neg) } else { x };
            return f80_j1_dd(x_adj, mode);
        }
        _ => {}
    }
    if m > MAX_STEPS {
        return None;
    }
    let d = float::decode(x);
    if d.kind != Kind::Finite || !(-900..=500).contains(&d.top()) {
        return None;
    }
    let neg = flip != (m % 2 == 1 && d.neg);
    let an = Num { neg: false, ..d };
    let ax = wide_dd::dd_of_f80(&an)?;
    let (y, eps, scale) = if ax.hi * ax.hi <= (m + 1) as f64 {
        let (y, eps, e) = jn_series_dd(m, ax);
        let y_exp = ((y.hi.to_bits() >> 52) & 0x7ff) as i32 - 1023 + e;
        if y_exp < -16455 && eps < 0.25 * dd::abs(y.hi) {
            return Some(elem::underflow(neg, mode));
        }
        (y, eps, e)
    } else {
        let up = (m as f64) <= ax.hi;
        if !up && ax.hi > MAX_STEPS as f64 {
            return None;
        }
        let [j0, j1, y0, y1] = base01(&an)?;
        let r = Dd::from(1.0).div(ax);
        // RANGE: ax.hi in (sqrt(3), MAX_STEPS] when !up (series and MAX_STEPS checks above).
        let stop = if up { m } else { ax.hi as u64 };
        let wj = forward_dd(ax.hi, r, j0, j1, stop)?;
        let wy = forward_dd(ax.hi, r, y0, y1, stop)?;
        let ey = ybound(ax.hi, &wy)?;
        let ej = cas(ax.hi, &wj, dd::abs(wy.f.hi) * SLK + ey);
        let ej = tight(ax.hi, &wj, &wy, ej, ey).0;
        if up {
            (wj.f, ej, 0)
        } else {
            let (q, e, rel) = miller_dd(ax.hi, r, m, stop)?;
            let y = wj.f.mul(q);
            (y, (dd::abs(q.hi) * ej + dd::abs(y.hi) * (rel + E102)) * SLK, e)
        }
    };
    let y = if neg { y.neg() } else { y };
    wide_dd::decide_abs::<F>(y, scale, eps, mode)
}

/// `ynl(n, x)` in double-double with Ziv rounding test (`F` is x87 `F80`).
pub(super) fn f80_yn_dd<F: Float>(n: i32, x: F, mode: Rounding) -> Option<(F, Status)> {
    let d = float::decode(x);
    if d.kind != Kind::Finite || d.neg {
        return None;
    }
    let m = u64::from(n.unsigned_abs());
    let flip = m % 2 == 1 && n < 0;
    match m {
        0 => return f80_y0_dd(x, mode),
        1 => {
            if !flip {
                return f80_y1_dd(x, mode);
            }
            let mirrored = match mode {
                Rounding::Up => Rounding::Down,
                Rounding::Down => Rounding::Up,
                other => other,
            };
            let (v, st) = f80_y1_dd(x, mirrored)?;
            return Some((float::with_sign(v, !float::decode(v).neg), st));
        }
        _ => {}
    }
    if m > MAX_STEPS || !(-900..=500).contains(&d.top()) {
        return None;
    }
    let ax = wide_dd::dd_of_f80(&d)?;
    let r = Dd::from(1.0).div(ax);
    let (y, eps) = if (m as f64) <= ax.hi {
        let [j0, j1, y0, y1] = base01(&d)?;
        let wy = forward_dd(ax.hi, r, y0, y1, m)?;
        let ey = ybound(ax.hi, &wy)?;
        let wj = forward_dd(ax.hi, r, j0, j1, m)?;
        let ej = cas(ax.hi, &wj, dd::abs(wy.f.hi) * SLK + ey);
        (wy.f, tight(ax.hi, &wj, &wy, ej, ey).1)
    } else {
        let (_, y0) = eval01(0, &d, true)?;
        let (_, y1) = eval01(1, &d, true)?;
        let wy = forward_dd(ax.hi, r, unscale(y0), unscale(y1), m)?;
        let ey = ybound(ax.hi, &wy)?;
        (wy.f, ey)
    };
    let y = if flip { y.neg() } else { y };
    wide_dd::decide_abs::<F>(y, 0, eps, mode)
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

    /// Spec §10.3 (D-10.13): `j0l`, `j1l`, `y0l`, `y1l` double-double tiers match `*_accurate`
    /// bit-for-bit (value and status) across all four rounding modes, zeros, boundaries, and huge
    /// arguments.
    #[test]
    fn f80_bessel01_matches_accurate_all_modes() {
        let edges = [
            0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN,
            1e-300, 1e-20, 1e-5, 0.5, 1.0,
            // Near first zeros of J0, J1, Y0, Y1
            2.404825557695773, 3.8317059702075125, 0.8935769662791675, 2.197141326031017,
            7.999999999, 8.0, 8.000000001, 15.999999, 16.0, 16.000001,
            32.0, 63.9999, 64.0, 64.0001, 100.0, 1500.0, 1501.0, 1e6, 1e20, 1e200,
            -1.0, -2.404825557695773, -10.0, -100.0,
        ];
        for &v in &edges {
            let x = f80(v);
            for mode in MODES {
                assert_eq!(special::j0(x, mode), special::j0_accurate(x, mode), "j0({v}) {mode:?}");
                assert_eq!(special::j1(x, mode), special::j1_accurate(x, mode), "j1({v}) {mode:?}");
                assert_eq!(special::y0(x, mode), special::y0_accurate(x, mode), "y0({v}) {mode:?}");
                assert_eq!(special::y1(x, mode), special::y1_accurate(x, mode), "y1({v}) {mode:?}");
            }
        }
        // Extreme x87 exponents (subnormals and 2^10000).
        let extremes = [
            F80(1),
            f80_raw(false, 1 << 63, -16380),
            f80_raw(false, (1 << 63) | 999, -1000),
            f80_raw(false, (1 << 63) | 999, 1000),
            f80_raw(false, (1 << 63) | 999, 10000),
            f80_raw(false, (1 << 63) | 999, 16380),
        ];
        for x in extremes {
            for mode in MODES {
                assert_eq!(special::j0(x, mode), special::j0_accurate(x, mode), "j0({x:?}) {mode:?}");
                assert_eq!(special::j1(x, mode), special::j1_accurate(x, mode), "j1({x:?}) {mode:?}");
                assert_eq!(special::y0(x, mode), special::y0_accurate(x, mode), "y0({x:?}) {mode:?}");
                assert_eq!(special::y1(x, mode), special::y1_accurate(x, mode), "y1({x:?}) {mode:?}");
            }
        }
        let mut g = Rng(0x2468_ace0_1357_9bdf);
        let mut dec = [0usize; 4];
        let mut total = 0usize;
        for _ in 0..400 {
            let top = [-60, -10, -1, 0, 1, 2, 3, 4, 5, 6, 8, 12, 30, 100][(g.next() as usize) % 14];
            let x = f80_raw(false, g.next(), top);
            for mode in MODES {
                total += 1;
                if f80_j0_dd(x, mode).is_some() { dec[0] += 1; }
                if f80_j1_dd(x, mode).is_some() { dec[1] += 1; }
                if f80_y0_dd(x, mode).is_some() { dec[2] += 1; }
                if f80_y1_dd(x, mode).is_some() { dec[3] += 1; }
                assert_eq!(special::j0(x, mode), special::j0_accurate(x, mode), "j0({x:?}) {mode:?}");
                assert_eq!(special::j1(x, mode), special::j1_accurate(x, mode), "j1({x:?}) {mode:?}");
                assert_eq!(special::y0(x, mode), special::y0_accurate(x, mode), "y0({x:?}) {mode:?}");
                assert_eq!(special::y1(x, mode), special::y1_accurate(x, mode), "y1({x:?}) {mode:?}");
            }
        }
        for (idx, d) in dec.iter().enumerate() {
            assert!(d * 100 >= total * 98, "bessel01[{idx}] decided {d}/{total}");
        }
    }

    /// Spec §10.3 (D-10.13): `jnl` and `ynl` double-double tiers match `*_accurate` bit-for-bit
    /// across all four rounding modes, positive and negative orders, oscillatory and monotonic
    /// regimes, and edge cases.
    #[test]
    fn f80_bessel_n_matches_accurate_all_modes() {
        let orders = [-10, -3, -2, -1, 0, 1, 2, 3, 5, 10, 25, 80];
        let xs = [
            0.0, -0.0, f64::INFINITY, f64::NAN,
            0.01, 0.5, 1.5, 3.7, 7.5, 12.25, 25.5, 70.0, 150.0, -3.7, -25.5,
        ];
        let mut jn_dec = 0usize;
        let mut yn_dec = 0usize;
        let mut jn_tot = 0usize;
        let mut yn_tot = 0usize;
        for &n in &orders {
            for &v in &xs {
                let x = f80(v);
                for mode in MODES {
                    if v.is_finite() && v != 0.0 {
                        jn_tot += 1;
                        if f80_jn_dd(n, x, mode).is_some() { jn_dec += 1; }
                        if v > 0.0 {
                            yn_tot += 1;
                            if f80_yn_dd(n, x, mode).is_some() { yn_dec += 1; }
                        }
                    }
                    assert_eq!(special::jn(n, x, mode), special::jn_accurate(n, x, mode), "jn({n}, {v}) {mode:?}");
                    assert_eq!(special::yn(n, x, mode), special::yn_accurate(n, x, mode), "yn({n}, {v}) {mode:?}");
                }
            }
        }
        assert!(jn_dec * 100 >= jn_tot * 90, "jn decided {jn_dec}/{jn_tot}");
        assert!(yn_dec * 100 >= yn_tot * 90, "yn decided {yn_dec}/{yn_tot}");
    }
}
