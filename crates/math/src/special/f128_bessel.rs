//! 192-bit fixed-point first tier for binary128 (`_Float128`, 113-bit significand) Bessel
//! functions `j0`, `j1`, `y0`, `y1`, `jn`, and `yn` (spec §10.3).
//!
//! * Orders 0 and 1 (`x > 0`):
//!   - Tiny `x` (`< 2^-59` for `J0`/`J1`, `< 2^-75` for `Y0`, `< 2^-80` for `Y1`): leading terms.
//!   - `x < 16`: 192-bit power series in `z = x^2 / 4` using precomputed reciprocals and harmonics.
//!   - `16 <= x < 64`: 3-stage Chebyshev expansions of the Hankel envelopes `P_nu(1/x)` and
//!     `x * Q_nu(1/x)` on `[16, 32)` and `[32, 64)` combined with `wide_int::quad::sin_cos_q`.
//!   - `x >= 64`: 192-bit Hankel asymptotic expansion with `wide_int::quad::sin_cos_q`.
//! * Orders `2 <= |n| <= 2048`:
//!   - Small `x` (`x^2 <= 2(m + 1)`): direct 192-bit power series for `J_m`.
//!   - Low orders (`m <= 12`, oscillatory `J_m` and all `Y_m`): forward recurrence with exact
//!     triangle-inequality error tracking.
//!   - Higher orders (`m > 12`): forward recurrence with Casoratian error bound and modulus
//!     tightening, plus Miller backward recurrence with Gautschi's relative bound for `J_m`
//!     when `m > x`.
//!
//! Every result goes through Ziv's rounding test (`round_q_abs` / `round_q_f64_err`); near zeros
//! or whenever the error bound cannot decide rounding, `None` delegates to `*_accurate`.

use core::cmp::Ordering;

use crate::dd;
use crate::elem;
use crate::float::{self, Exact, Float, Kind, Num};
use crate::status::{Rounding, Status};
use crate::wide::near_one;
use crate::wide_int::quad::explog::{QVal, div_q, ln_w3, mul_q, round_exp_signed, unpack_f128};
use crate::wide_int::quad::{ONE, round_within, sin_cos_q};

use super::f128_q::{
    ERR_140, Q_EULER, Q_SQRT_HALF, Q_TWO_OVER_PI, Q_ZERO, clenshaw_q, q_add, q_div, q_from_const,
    q_from_u64, q_is_zero, q_mul, q_mul_u64, q_neg, q_recip_refined, q_sqrt, q_sub, q_to_f64,
    q_top, round_q_abs, round_q_f64_err,
};
use super::f128_tables as ft;

/// `(value, abs_err_exp)` where `|value - true| < 2^abs_err_exp`.
type Approx = (QVal, i32);

const E175: f64 = f64::from_bits(0x3500_0000_0000_0000); // 2^-175
const E160: f64 = f64::from_bits(0x35f0_0000_0000_0000); // 2^-160
const E150: f64 = f64::from_bits(0x3690_0000_0000_0000); // 2^-150
const E20: f64 = f64::from_bits(0x3eb0_0000_0000_0000); // 2^-20
const LIM: f64 = f64::from_bits(0x7bf0_0000_0000_0000); // 2^960
const JFLOOR: f64 = f64::from_bits(0x03f0_0000_0000_0000); // 2^-960
const PI_2_UP: f64 = core::f64::consts::FRAC_PI_2 * 1.000_001;
const SLK: f64 = 1.001;
const MAX_STEPS: u64 = 2048;

/// `ln(x / 2)` for positive `ax` (`Q_ZERO` when `x == 2` exactly).
#[inline]
fn ln_half_x(ax: QVal) -> Option<QVal> {
    if ax.e == -190 && ax.m == ONE { Some(Q_ZERO) } else { ln_w3(ax.m, ax.e - 1) }
}

/// Convert an error exponent `e` into a conservative `f64` bound `2^e`.
#[inline]
fn exp2_f64(e: i32) -> f64 {
    if e < -1022 {
        0.0
    } else if e > 1023 {
        f64::INFINITY
    } else {
        f64::from_bits(((e + 1023) as u64) << 52)
    }
}

/// Power series for `(J_nu(x), Y_nu(x))` on `0 < x < 16.0` (`nu` is 0 or 1).
fn series01_q(nu: usize, ax: QVal, want_y: bool) -> Option<(Approx, Approx)> {
    let z = mul_q(ax, ax).ldexp(-2);
    let zf = q_to_f64(z);
    let mut sj = QVal::ONE;
    let mut sy = if nu == 0 { Q_ZERO } else { q_from_const(ft::BESSEL_H_PAIR[0]) };
    let mut term = QVal::ONE;
    let mut tmax_e = 0i32;
    let mut converged = false;
    for k in 1..=ft::INV_K2.len() {
        let inv = q_from_const(if nu == 0 { ft::INV_K2[k - 1] } else { ft::INV_KK1[k - 1] });
        term = q_neg(mul_q(mul_q(term, z), inv));
        let te = q_top(term);
        if te > tmax_e {
            tmax_e = te;
        }
        sj = q_add(sj, term);
        if want_y {
            let hk = q_from_const(if nu == 0 { ft::BESSEL_H[k - 1] } else { ft::BESSEL_H_PAIR[k] });
            sy = q_add(sy, mul_q(term, hk));
        }
        let denom = if nu == 0 { (k * k) as f64 } else { (k * (k + 1)) as f64 };
        if denom > zf && te < tmax_e - 168 {
            converged = true;
            break;
        }
    }
    if !converged {
        return None;
    }
    let ej_s = tmax_e - 170;
    if nu == 0 {
        let j0 = sj;
        if !want_y {
            return Some(((j0, ej_s), (Q_ZERO, -1000)));
        }
        let ln_x2_g = q_add(ln_half_x(ax)?, Q_EULER);
        let y0 = q_mul(Q_TWO_OVER_PI, q_sub(q_mul(ln_x2_g, j0), sy));
        let lt = if q_is_zero(ln_x2_g) { 0 } else { q_top(ln_x2_g).max(0) };
        let jt = if q_is_zero(j0) { -200 } else { q_top(j0) };
        let yt = if q_is_zero(y0) { -200 } else { q_top(y0) };
        let ey = (lt + jt - 142).max(lt.max(4) + tmax_e - 166).max(yt - 170);
        return Some(((j0, ej_s), (y0, ey)));
    }
    let half_x = ax.ldexp(-1);
    let j1 = q_mul(half_x, sj);
    let ej = q_top(half_x) + ej_s + 1;
    if !want_y {
        return Some(((j1, ej), (Q_ZERO, -1000)));
    }
    let ln_x2_g = q_add(ln_half_x(ax)?, Q_EULER);
    let inv_term = div_q(Q_TWO_OVER_PI, ax).signed(true);
    let reg = q_mul(Q_TWO_OVER_PI, q_sub(q_mul(ln_x2_g, j1), q_mul(half_x, sy)));
    let y1 = q_add(inv_term, reg);
    let lt = if q_is_zero(ln_x2_g) { 0 } else { q_top(ln_x2_g).max(0) };
    let jt = if q_is_zero(j1) { -200 } else { q_top(j1) };
    let ey = (q_top(inv_term) - 157)
        .max(lt + jt - 142)
        .max(q_top(half_x) + lt.max(4) + tmax_e - 166);
    Some(((j1, ej), (y1, ey)))
}

/// Combine `(P, Q)` with `(sin x, cos x)` and `amp = sqrt(2 / (pi * x))` into `(J_nu, Y_nu)`.
#[inline]
fn combine_pq(nu: usize, p: QVal, q: QVal, s: QVal, c: QVal, amp: QVal) -> (QVal, QVal) {
    let (sc, cc) = if nu == 0 {
        (q_mul(q_sub(s, c), Q_SQRT_HALF), q_mul(q_add(c, s), Q_SQRT_HALF))
    } else {
        (q_neg(q_mul(q_add(s, c), Q_SQRT_HALF)), q_mul(q_sub(s, c), Q_SQRT_HALF))
    };
    let j = q_mul(amp, q_sub(q_mul(p, cc), q_mul(q, sc)));
    let y = q_mul(amp, q_add(q_mul(p, sc), q_mul(q, cc)));
    (j, y)
}

/// Phase-amplitude evaluation for `(J_nu(x), Y_nu(x))` on `16.0 <= x < 64.0`.
fn mid01_with_sc(nu: usize, top: i32, inv_x: QVal, amp: QVal, s: QVal, c: QVal) -> (Approx, Approx) {
    let u = q_sub(inv_x.ldexp(top + 2), q_from_u64(3));
    let (pt, qt) = match (top == 4, nu == 0) {
        (true, true) => (&ft::BESSEL_P0_16_32, &ft::BESSEL_Q0_16_32),
        (true, false) => (&ft::BESSEL_P1_16_32, &ft::BESSEL_Q1_16_32),
        (false, true) => (&ft::BESSEL_P0_32_64, &ft::BESSEL_Q0_32_64),
        (false, false) => (&ft::BESSEL_P1_32_64, &ft::BESSEL_Q1_32_64),
    };
    let p = clenshaw_q(u, pt);
    let q = q_mul(clenshaw_q(u, qt), inv_x);
    let (j, y) = combine_pq(nu, p, q, s, c, amp);
    let err = q_top(amp) - 148;
    ((j, err), (y, err))
}

/// Hankel asymptotic expansion for `(J_nu(x), Y_nu(x))` on `x >= 64.0` (up to `2^16383`).
fn hankel01_with_sc(nu: usize, inv_x: QVal, amp: QVal, s: QVal, c: QVal) -> (Approx, Approx) {
    let inv_8x = inv_x.ldexp(-3);
    let mu = if nu == 0 { 0i64 } else { 4i64 };
    let (mut p, mut q) = (QVal::ONE, Q_ZERO);
    let mut term = QVal::ONE;
    let mut last_e = -200i32;
    for k in 1..=ft::INV_K.len() {
        let odd = 2 * k as i64 - 1;
        let num = mu - odd * odd;
        let mut next = mul_q(
            q_mul_u64(mul_q(term, inv_8x), num.unsigned_abs()),
            q_from_const(ft::INV_K[k - 1]),
        );
        if num < 0 {
            next = q_neg(next);
        }
        let ne = q_top(next);
        if ne < -168 || (k > 2 && ne > q_top(term)) {
            last_e = ne;
            break;
        }
        term = next;
        last_e = ne;
        match k & 3 {
            1 => q = q_add(q, term),
            2 => p = q_sub(p, term),
            3 => q = q_sub(q, term),
            _ => p = q_add(p, term),
        }
    }
    let (j, y) = combine_pq(nu, p, q, s, c, amp);
    let err = (q_top(amp) - 148).max(q_top(amp) + last_e + 4);
    ((j, err), (y, err))
}

/// `(J_nu(|x|), Y_nu(|x|))` for positive finite `an` (`|x| >= 2^-80`).
fn eval01_q(nu: usize, an: &Num, want_y: bool) -> Option<(Approx, Approx)> {
    let (m, e) = unpack_f128(an)?;
    let ax = QVal::from_norm(false, m, e);
    let top = an.top();
    if top < 4 {
        return series01_q(nu, ax, want_y);
    }
    let (s, c) = sin_cos_q(an)?;
    let inv_x = div_q(QVal::ONE, ax);
    let amp = q_sqrt(mul_q(Q_TWO_OVER_PI, inv_x));
    if top < 6 {
        Some(mid01_with_sc(nu, top, inv_x, amp, s, c))
    } else {
        Some(hankel01_with_sc(nu, inv_x, amp, s, c))
    }
}

/// `[J0, J1, Y0, Y1]` for positive finite `an` (`sin_cos` and `amp` shared when `x >= 16`).
fn eval01_pair_q(an: &Num, want_y: bool) -> Option<[Approx; 4]> {
    let (m, e) = unpack_f128(an)?;
    let ax = QVal::from_norm(false, m, e);
    let top = an.top();
    if top < 4 {
        let (j0, y0) = series01_q(0, ax, want_y)?;
        let (j1, y1) = series01_q(1, ax, want_y)?;
        return Some([j0, j1, y0, y1]);
    }
    let (s, c) = sin_cos_q(an)?;
    let inv_x = div_q(QVal::ONE, ax);
    let amp = q_sqrt(mul_q(Q_TWO_OVER_PI, inv_x));
    let ((j0, y0), (j1, y1)) = if top < 6 {
        (mid01_with_sc(0, top, inv_x, amp, s, c), mid01_with_sc(1, top, inv_x, amp, s, c))
    } else {
        (hankel01_with_sc(0, inv_x, amp, s, c), hankel01_with_sc(1, inv_x, amp, s, c))
    };
    Some([j0, j1, y0, y1])
}

/// `j0f128(x)` in 192-bit arithmetic with Ziv rounding test (`F` is binary128).
pub(super) fn f128_j0<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    let n = float::decode(x);
    if n.kind != Kind::Finite {
        return None;
    }
    if n.top() < -59 {
        return Some(near_one(false, false, mode));
    }
    let an = Num { neg: false, ..n };
    let ((j, err), _) = eval01_q(0, &an, false)?;
    round_q_abs::<F>(j, err, mode)
}

/// `j1f128(x)` in 192-bit arithmetic with Ziv rounding test (`F` is binary128).
pub(super) fn f128_j1<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    let n = float::decode(x);
    if n.kind != Kind::Finite {
        return None;
    }
    let top = n.top();
    if top < -59 {
        if top < -16380 {
            return None;
        }
        // J1(x) = (x/2)(1 - x^2/8 + ...): strictly inside |x|/2 by < 2^-120 relative.
        let sig = (n.sig << 15) - 1;
        let (r, flags) = float::round::<F>(
            Exact { neg: n.neg, sig, exp: n.exp - 16, sticky: true },
            mode,
        );
        return Some((r, float::range_errno(r, Status::flags(flags))));
    }
    let an = Num { neg: false, ..n };
    let ((j, err), _) = eval01_q(1, &an, false)?;
    let j = if n.neg { q_neg(j) } else { j };
    round_q_abs::<F>(j, err, mode)
}

/// `y0f128(x)` in 192-bit arithmetic with Ziv rounding test (`F` is binary128).
pub(super) fn f128_y0<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    let n = float::decode(x);
    if n.kind != Kind::Finite || n.neg {
        return None;
    }
    if n.top() < -75 {
        let (m, e) = unpack_f128(&n)?;
        let ax = QVal::from_norm(false, m, e);
        let ln_x2 = ln_w3(ax.m, ax.e - 1)?;
        let v = mul_q(Q_TWO_OVER_PI, q_add(ln_x2, Q_EULER));
        return round_within::<F>(v.neg, v.m, v.e, mode, ERR_140);
    }
    let (_, (y, err)) = eval01_q(0, &n, true)?;
    round_q_abs::<F>(y, err, mode)
}

/// `y1f128(x)` in 192-bit arithmetic with Ziv rounding test (`F` is binary128).
pub(super) fn f128_y1<F: Float>(x: F, mode: Rounding) -> Option<(F, Status)> {
    let n = float::decode(x);
    if n.kind != Kind::Finite || n.neg {
        return None;
    }
    let top = n.top();
    if top < -80 {
        if top <= -16382 {
            return None;
        }
        let (m, e) = unpack_f128(&n)?;
        let ax = QVal::from_norm(false, m, e);
        let v = div_q(Q_TWO_OVER_PI, ax).signed(true);
        return round_exp_signed::<F>(true, v.m, v.e, mode, ERR_140);
    }
    let (_, (y, err)) = eval01_q(1, &n, true)?;
    round_q_abs::<F>(y, err, mode)
}

// ----------------------------------------------------------------------------- jn / yn (|n| >= 2)

/// Direct power series for `J_m(x)` when `x^2 <= 2(m + 1)` (`m >= 2`).
fn jn_series_q(m: u64, ax: QVal) -> (QVal, i32) {
    let h = ax.ldexp(-1);
    let (mut num, mut den) = (QVal::ONE, QVal::ONE);
    for k in 1..=m {
        num = mul_q(num, h);
        den = q_mul_u64(den, k);
    }
    let lead = div_q(num, den);
    let z = mul_q(ax, ax).ldexp(-2);
    let mut s = QVal::ONE;
    let mut term = QVal::ONE;
    for k in 1..=ft::INV_K.len() {
        let step = mul_q(mul_q(term, z), q_from_const(ft::INV_K[k - 1]));
        term = q_neg(q_div(step, q_from_u64(m + k as u64)));
        s = q_add(s, term);
        if q_is_zero(term) || q_top(term) < -168 {
            break;
        }
    }
    let y = q_mul(lead, s);
    (y, q_top(y) - 148)
}

/// Forward recurrence `f_{k+1} = (2k/x) f_k - f_{k-1}` with exact triangle-inequality error bound
/// (used for low orders `m <= 12`).
fn forward_q_direct(r2: QVal, f0: Approx, f1: Approx, m: u64) -> Option<Approx> {
    let (mut a, mut ea) = f0;
    let (mut b, mut eb) = f1;
    for k in 1..m {
        let rk = q_mul_u64(r2, k);
        let p = q_mul(b, rk);
        let c = q_sub(p, a);
        if !q_is_zero(c) && q_top(c) > 16400 {
            return None;
        }
        let pt = if q_is_zero(p) { -20000 } else { q_top(p) };
        let ec = (eb + q_top(rk) + 1).max(ea).max(pt - 180) + 2;
        a = b;
        ea = eb;
        b = c;
        eb = ec;
    }
    Some((b, eb))
}

struct FwdQ {
    f: QVal,
    s: f64,
    sj: f64,
    jb: f64,
}

/// Forward recurrence with Casoratian error accumulation for `m > 12`.
fn forward_q_cas(xf: f64, r2: QVal, f0: Approx, f1: Approx, m: u64) -> Option<FwdQ> {
    let h = 0.5 * xf;
    let jb = |u: f64| u.clamp(JFLOOR, 1.0);
    let mut tk = h;
    let (mut a, mut b) = (f0.0, f1.0);
    let (e0, e1) = (exp2_f64(f0.1), exp2_f64(f1.1));
    let mut s = e0 + e1;
    let mut sj = e1 + e0 * jb(tk);
    for k in 1..m {
        let p = q_mul(b, q_mul_u64(r2, k));
        let pf = dd::abs(q_to_f64(p));
        if !matches!(pf.partial_cmp(&LIM), Some(Ordering::Less | Ordering::Equal)) {
            return None;
        }
        let c = q_sub(p, a);
        let rho = E175 * (pf + dd::abs(q_to_f64(c)));
        s += rho;
        sj += rho * jb(tk);
        tk = tk * h / (k + 1) as f64;
        a = b;
        b = c;
    }
    Some(FwdQ { f: b, s, sj, jb: jb(tk) })
}

fn cas_q(xf: f64, w: &FwdQ, ym: f64) -> f64 {
    PI_2_UP * xf * (ym * w.sj + (ym + w.jb) * w.jb * w.s) * SLK
}

fn ybound_q(xf: f64, w: &FwdQ) -> Option<f64> {
    let beta = PI_2_UP * xf * (w.sj + w.jb * w.s) * SLK;
    if !matches!(beta.partial_cmp(&E20), Some(Ordering::Less | Ordering::Equal)) {
        return None;
    }
    Some(cas_q(xf, w, dd::abs(q_to_f64(w.f)) * SLK) * 1.000_002)
}

fn tight_q(xf: f64, wj: &FwdQ, wy: &FwdQ, ej: f64, ey: f64) -> (f64, f64) {
    let (aj, ay) = (dd::abs(q_to_f64(wj.f)) * SLK, dd::abs(q_to_f64(wy.f)) * SLK);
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

/// Miller backward recurrence in 192-bit `QVal` from `top` down to `stop`, returning
/// `(J_n / J_stop, rel_err)`.
fn miller_q(xf: f64, r2: QVal, n: u64, stop: u64) -> Option<(QVal, f64)> {
    let q = |j: u64| xf / ((2 * j) as f64 - xf);
    let span = (n - stop) as f64;
    let (mut p, mut top, mut qj) = (1.0f64, n, q(n));
    loop {
        let qn = q(top + 1);
        p *= qj * qn;
        if p * SLK * span <= E160 {
            break;
        }
        top += 1;
        if top - stop > MAX_STEPS {
            return None;
        }
        qj = qn;
    }
    let (mut a, mut b) = (Q_ZERO, QVal::ONE);
    let mut vn = b;
    let mut k = top;
    while k > stop {
        let c = q_sub(q_mul(b, q_mul_u64(r2, k)), a);
        a = b;
        b = c;
        k -= 1;
        if k == n {
            vn = b;
        }
    }
    if q_is_zero(b) {
        return None;
    }
    let rel = 1.01 * (span * (top + 1 - stop) as f64 * E175 + span * p * SLK) + E150;
    Some((q_div(vn, b), rel))
}

/// Ceiling of `log2(v)` for a positive finite `f64` `v`, or `None` if non-finite.
#[inline]
fn f64_ceil_exp(v: f64) -> Option<i32> {
    if !v.is_finite() {
        return None;
    }
    if v <= 0.0 {
        return Some(-1022);
    }
    let eb = ((v.to_bits() >> 52) & 0x7ff) as i32;
    Some(if eb == 0 { -1021 } else { eb - 1022 })
}

/// Casoratian forward + optional Miller backward step for `jnf128` (`m > 12` or `m > xf`).
fn jn_cas_miller<F: Float>(
    an: &Num,
    xf: f64,
    r2: QVal,
    m: u64,
    up: bool,
    neg: bool,
    mode: Rounding,
) -> Option<(F, Status)> {
    let [j0, j1, y0, y1] = eval01_pair_q(an, true)?;
    // RANGE: xf in (sqrt(6), MAX_STEPS] when !up (series and MAX_STEPS checks in caller).
    let stop = if up { m } else { (xf as u64).max(2) };
    let wj = forward_q_cas(xf, r2, j0, j1, stop)?;
    let wy = forward_q_cas(xf, r2, y0, y1, stop)?;
    let ey = ybound_q(xf, &wy)?;
    let ej = cas_q(xf, &wj, dd::abs(q_to_f64(wy.f)) * SLK + ey);
    let ej = tight_q(xf, &wj, &wy, ej, ey).0;
    if up {
        return round_q_f64_err::<F>(if neg { q_neg(wj.f) } else { wj.f }, ej, mode);
    }
    let (q, rel) = miller_q(xf, r2, m, stop)?;
    let y = q_mul(wj.f, q);
    if q_is_zero(q) || q_is_zero(y) {
        return None;
    }
    let ej_exp = f64_ceil_exp(ej)?;
    let rel_exp = f64_ceil_exp(rel + E150)?;
    let err_exp = (q_top(q) + ej_exp + 2).max(q_top(y) + rel_exp + 2);
    round_q_abs::<F>(if neg { q_neg(y) } else { y }, err_exp, mode)
}

/// `jnf128(n, x)` in 192-bit arithmetic with Ziv rounding test (`F` is binary128).
pub(super) fn f128_jn<F: Float>(n: i32, x: F, mode: Rounding) -> Option<(F, Status)> {
    let m = u64::from(n.unsigned_abs());
    let flip = m % 2 == 1 && n < 0;
    match m {
        0 => return f128_j0(x, mode),
        1 => {
            let x_adj = if flip { float::with_sign(x, !float::decode(x).neg) } else { x };
            return f128_j1(x_adj, mode);
        }
        _ => {}
    }
    if m > MAX_STEPS {
        return None;
    }
    let d = float::decode(x);
    if d.kind != Kind::Finite || d.top() < -180 || d.top() > 500 {
        return None;
    }
    let neg = flip != (m % 2 == 1 && d.neg);
    let an = Num { neg: false, ..d };
    let (sig_m, sig_e) = unpack_f128(&an)?;
    let ax = QVal::from_norm(false, sig_m, sig_e);
    let xf = q_to_f64(ax);
    if xf * xf <= 2.0 * (m + 1) as f64 {
        let (y, err) = jn_series_q(m, ax);
        let y = if neg { q_neg(y) } else { y };
        if !q_is_zero(y) && q_top(y) < -16505 && err < q_top(y) - 2 {
            return Some(elem::underflow(neg, mode));
        }
        return round_q_abs::<F>(y, err, mode);
    }
    let r2 = q_recip_refined(ax).ldexp(1);
    let up = (m as f64) <= xf;
    if up && m <= 12 {
        let [j0, j1, _, _] = eval01_pair_q(&an, false)?;
        let (y, err) = forward_q_direct(r2, j0, j1, m)?;
        return round_q_abs::<F>(if neg { q_neg(y) } else { y }, err, mode);
    }
    if !up && xf > MAX_STEPS as f64 {
        return None;
    }
    jn_cas_miller::<F>(&an, xf, r2, m, up, neg, mode)
}

/// `ynf128(n, x)` in 192-bit arithmetic with Ziv rounding test (`F` is binary128).
pub(super) fn f128_yn<F: Float>(n: i32, x: F, mode: Rounding) -> Option<(F, Status)> {
    let d = float::decode(x);
    if d.kind != Kind::Finite || d.neg {
        return None;
    }
    let m = u64::from(n.unsigned_abs());
    let flip = m % 2 == 1 && n < 0;
    match m {
        0 => return f128_y0(x, mode),
        1 => {
            if !flip {
                return f128_y1(x, mode);
            }
            let mirrored = match mode {
                Rounding::Up => Rounding::Down,
                Rounding::Down => Rounding::Up,
                other => other,
            };
            let (v, st) = f128_y1(x, mirrored)?;
            return Some((float::with_sign(v, !float::decode(v).neg), st));
        }
        _ => {}
    }
    if m > MAX_STEPS || !(-80..=500).contains(&d.top()) {
        return None;
    }
    let (sig_m, sig_e) = unpack_f128(&d)?;
    let ax = QVal::from_norm(false, sig_m, sig_e);
    let r2 = q_recip_refined(ax).ldexp(1);
    if m <= 12 {
        let [_, _, y0, y1] = eval01_pair_q(&d, true)?;
        let (y, err) = forward_q_direct(r2, y0, y1, m)?;
        return round_q_abs::<F>(if flip { q_neg(y) } else { y }, err, mode);
    }
    let xf = q_to_f64(ax);
    let [j0, j1, y0, y1] = eval01_pair_q(&d, true)?;
    let wy = forward_q_cas(xf, r2, y0, y1, m)?;
    let ey = ybound_q(xf, &wy)?;
    let eps = if (m as f64) <= xf {
        let wj = forward_q_cas(xf, r2, j0, j1, m)?;
        let ej = cas_q(xf, &wj, dd::abs(q_to_f64(wy.f)) * SLK + ey);
        tight_q(xf, &wj, &wy, ej, ey).1
    } else {
        ey
    };
    round_q_f64_err::<F>(if flip { q_neg(wy.f) } else { wy.f }, eps, mode)
}

#[cfg(test)]
mod tests {
    // Spec clause: §10.3 (_Float128 j0/j1/y0/y1/jn/yn correctly rounded in all four modes).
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

    /// Spec §10.3: `j0f128`, `j1f128`, `y0f128`, `y1f128` 192-bit fast paths match `*_accurate`
    /// bit-for-bit across all four rounding modes, zeros, boundaries, and huge exponents.
    #[test]
    fn f128_bessel01_matches_accurate_all_modes() {
        let edges = [
            0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN,
            1e-300, 1e-25, 1e-5, 0.5, 1.0, 2.0,
            // Near first zeros of J0, J1, Y0, Y1
            2.404825557695773, 3.8317059702075125, 0.8935769662791675, 2.197141326031017,
            15.999999, 16.0, 16.000001, 20.0, 31.999999, 32.0, 32.000001,
            63.9999, 64.0, 64.0001, 100.0, 1500.0, 1e6, 1e20, 1e200,
            -1.0, -2.404825557695773, -16.0, -100.0,
        ];
        for &v in &edges {
            let x = f128(v);
            for mode in MODES {
                assert_eq!(special::j0(x, mode), special::j0_accurate(x, mode), "j0({v}) {mode:?}");
                assert_eq!(special::j1(x, mode), special::j1_accurate(x, mode), "j1({v}) {mode:?}");
                assert_eq!(special::y0(x, mode), special::y0_accurate(x, mode), "y0({v}) {mode:?}");
                assert_eq!(special::y1(x, mode), special::y1_accurate(x, mode), "y1({v}) {mode:?}");
            }
        }
        let extremes = [
            F128(1),
            f128_raw(false, 0, -16380),
            f128_raw(false, 999, -1000),
            f128_raw(false, 999, 1000),
            f128_raw(false, 999, 10000),
            f128_raw(false, 999, 16380),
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
        for _ in 0..240 {
            let top = [-90, -10, -1, 0, 1, 2, 3, 4, 5, 6, 8, 12, 30, 100][(g.next() as usize) % 14];
            let x = f128_raw(false, g.r128(), top);
            for mode in MODES {
                total += 1;
                if f128_j0(x, mode).is_some() { dec[0] += 1; }
                if f128_j1(x, mode).is_some() { dec[1] += 1; }
                if f128_y0(x, mode).is_some() { dec[2] += 1; }
                if f128_y1(x, mode).is_some() { dec[3] += 1; }
                assert_eq!(special::j0(x, mode), special::j0_accurate(x, mode), "j0({x:?}) {mode:?}");
                assert_eq!(special::j1(x, mode), special::j1_accurate(x, mode), "j1({x:?}) {mode:?}");
                assert_eq!(special::y0(x, mode), special::y0_accurate(x, mode), "y0({x:?}) {mode:?}");
                assert_eq!(special::y1(x, mode), special::y1_accurate(x, mode), "y1({x:?}) {mode:?}");
            }
        }
        for (idx, d) in dec.iter().enumerate() {
            assert!(d * 100 >= total * 98, "f128 bessel01[{idx}] decided {d}/{total}");
        }
    }

    /// Spec §10.3: `jnf128` and `ynf128` 192-bit fast paths match `*_accurate` bit-for-bit across
    /// all four rounding modes, positive and negative orders, oscillatory and monotonic regimes.
    #[test]
    fn f128_bessel_n_matches_accurate_all_modes() {
        let orders = [-15, -3, -2, -1, 0, 1, 2, 3, 5, 12, 15, 25, 60];
        let xs = [
            0.0, -0.0, f64::INFINITY, f64::NAN,
            0.01, 0.5, 1.5, 2.0, 3.7, 7.5, 12.25, 19.5, 25.5, 70.0, 150.0, -3.7, -25.5,
        ];
        let (mut jn_dec, mut yn_dec, mut jn_tot, mut yn_tot) = (0usize, 0usize, 0usize, 0usize);
        for &n in &orders {
            for &v in &xs {
                let x = f128(v);
                for mode in MODES {
                    if v.is_finite() && v != 0.0 {
                        jn_tot += 1;
                        if f128_jn(n, x, mode).is_some() { jn_dec += 1; }
                        if v > 0.0 {
                            yn_tot += 1;
                            if f128_yn(n, x, mode).is_some() { yn_dec += 1; }
                        }
                    }
                    assert_eq!(special::jn(n, x, mode), special::jn_accurate(n, x, mode), "jn({n}, {v}) {mode:?}");
                    assert_eq!(special::yn(n, x, mode), special::yn_accurate(n, x, mode), "yn({n}, {v}) {mode:?}");
                }
            }
        }
        assert!(jn_dec * 100 >= jn_tot * 90, "jnf128 decided {jn_dec}/{jn_tot}");
        assert!(yn_dec * 100 >= yn_tot * 90, "ynf128 decided {yn_dec}/{yn_tot}");
    }
}
