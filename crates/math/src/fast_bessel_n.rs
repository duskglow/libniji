//! `jn`, `yn` (`double` and `float`) of order `|n| >= 2` by three-term recurrence on the fast
//! tier's `J0`, `J1`, `Y0`, `Y1` kernels (Ziv's first step; D-10.76; spec
//! §10.3, D-10.13: correctly rounded in the caller's mode). Each entry builds a double-double
//! `y·2^e` with a proved absolute bound `eps·2^e` and settles it with the rounding test
//! ([`near64`], [`near32`]); `None` leaves the call to the 384-bit path unchanged. In short
//! (`x > 0`, `f_{k+1} = (2k/x)·f_k − f_{k−1}`,
//! A&S 9.1.27):
//!
//! * Forward (`yn` always; `jn` for `n <= x` and up to `⌊x⌋`): an error `δ` put into `f_{k+1}`
//!   reaches `f_m` as `δ·(πx/2)·(Y_k·J_m − J_k·Y_m)` (Casoratian, A&S 9.1.16), bounded with
//!   `|J_k| <= min(1, (x/2)^k/k!)` (A&S 9.1.60, 9.1.62) and `|Y_k| <= M_k <= M_m <= |Y_m| + |J_m|`
//!   (`M_ν² = J_ν² + Y_ν²` increases with `ν`: Nicholson's integral, DLMF 10.9.30). The initial
//!   errors are the kernels' bounds; each step adds at most `2^-100·(|c_k·f_k| + |f_{k+1}|)`
//!   (double-double products, quotient and sum: Joldes, Muller, Popescu, ACM TOMS 44 (2017)).
//! * Backward (`jn`, `n > x`, Miller's algorithm, Gautschi, SIAM Review 9 (1967)): `v_{N+1} = 0`,
//!   `v_N = 1`, down to `m = ⌊x⌋`, then `J_n = J_m·v_n/v_m`. For `k > x` the ratios
//!   `r_k = J_k/J_{k−1}` lie in `(0, q_k]`, `q_k = x/(2k − x) <= 1`, and the relative error of
//!   `v_k/v_{k−1}` obeys `ε_k <= 2^-99 + q_k·q_{k+1}·ε_{k+1}`, `ε_{N+1} = 1`; `N` is the first index
//!   with `(n − m)·Π_{j=n..N} q_j·q_{j+1} <= 2^-110`.
//! * Series (`jn`, `x² <= n + 1`): `(x/2)^n/n!·Σ (−x²/4)^k/(k!·(n+1)_k)` (A&S 9.1.10), terms
//!   alternating and falling by at least 4 each, the sum in `[3/4, 1]`.
//!
//! * Modulus (`m <= x`, both recurrences run): `|Y_k·J_m − J_k·Y_m| <= M_m²` (`tight`), which
//!   keeps the bound near the kernels' own on the oscillatory side.
//!
//! Declines: orders above [`MAX_STEPS`], `x` outside `[2^-990, 2^500]` (on the oscillatory side
//! from about `2^100`, where `tight` has no a priori cap), values beyond `2^960`
//! in a forward recurrence (`yn`'s overflow region stays with the 384-bit path), a bound that
//! does not settle (near the zeros of `J_n`, `Y_n`). Results below half the least subnormal
//! (`jn`'s underflow region) are settled as underflows; subnormal ones by [`fast64::settle`].

#![allow(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_possible_wrap)] // step counts below MAX_STEPS (exact in f64), exponents of bounded range

use core::cmp::Ordering;

use crate::dd::{self, two_prod, Dd};
use crate::fast32::{self, Fast};
use crate::fast64;
use crate::status::{Flags, Rounding, Status};

use super::{hankel_kernel, kernel, mirrored, table_kernel_pair_quick, E95, HANKEL, SMALL};

/// The largest order (and, for `n > x`, the largest number of steps) taken here.
pub const MAX_STEPS: u64 = 4096;
/// 2^-990: the least operand taken here.
pub const XMIN: f64 = f64::from_bits(0x0210_0000_0000_0000);
/// 2^500: the largest operand taken here.
pub const XMAX: f64 = f64::from_bits(0x5f30_0000_0000_0000);
/// 2^960: a forward recurrence declines beyond (Dekker's split stays below 2^996).
const LIM: f64 = f64::from_bits(0x7bf0_0000_0000_0000);
/// 2^-960: the floor of `min(1, (x/2)^k/k!)` (an upper bound stays one).
const JFLOOR: f64 = f64::from_bits(0x03f0_0000_0000_0000);
/// One forward step's error, relative to `|c_k·f_k| + |f_{k+1}|`.
const U_STEP: f64 = f64::from_bits(0x39b0_0000_0000_0000);
/// One backward step's relative error on a ratio (`2·2^-101 + 2^-104`, rounded up).
const U_BACK: f64 = f64::from_bits(0x39c0_0000_0000_0000);
/// π/2 rounded up, and the slack covering the `f64` roundings of the bounds' own sums.
const PI_2_UP: f64 = core::f64::consts::FRAC_PI_2 * 1.000_001;
const SLK: f64 = 1.001;
const U53: f64 = f64::from_bits(0x3ca0_0000_0000_0000);
const E20: f64 = f64::from_bits(0x3eb0_0000_0000_0000);
const E56: f64 = f64::from_bits(0x3c70_0000_0000_0000);
const E58: f64 = f64::from_bits(0x3c50_0000_0000_0000);
const E68: f64 = f64::from_bits(0x3bb0_0000_0000_0000);
const E70: f64 = f64::from_bits(0x3b90_0000_0000_0000);
const E72: f64 = f64::from_bits(0x3b70_0000_0000_0000);
const E100: f64 = f64::from_bits(0x39b0_0000_0000_0000);
const E102: f64 = f64::from_bits(0x3990_0000_0000_0000);
const E103: f64 = f64::from_bits(0x3980_0000_0000_0000);
const E107: f64 = f64::from_bits(0x3940_0000_0000_0000);
const E108: f64 = f64::from_bits(0x3930_0000_0000_0000);
const E110: f64 = f64::from_bits(0x3910_0000_0000_0000);
/// Largest order handled by the Tier-1 quick paths (`jn_quick`/`yn_quick`/`jnf_quick`/`ynf_quick`).
const QUICK_MAX_N: u64 = 256;
const P400: f64 = f64::from_bits(0x58f0_0000_0000_0000);
const P500: f64 = f64::from_bits(0x5f30_0000_0000_0000);
const M500: f64 = f64::from_bits(0x20b0_0000_0000_0000);

/// The unbiased exponent of a normal `v`.
fn expo(v: f64) -> i32 {
    ((v.to_bits() >> 52) & 0x7ff) as i32 - 1023
}

/// A forward recurrence at index `m`: the value, `S = Σδ`, `SJ = Σδ·Jb(anchor)` and `Jb(m)`.
struct Fwd {
    f: Dd,
    s: f64,
    sj: f64,
    jb: f64,
}

/// `r · ck` where `ck = 2*k` (`k <= 4096`, <= 13 sig bits) and `(rh, rl) = dd::split(r.hi)`:
/// `rh*ck` and `rl*ck` are both exact, avoiding all Dekker splits in recurrence loops.
#[inline(always)]
fn mul_int_presplit(r: Dd, rh: f64, rl: f64, ck: f64) -> Dd {
    let p = r.hi * ck;
    dd::fast_two_sum(p, ((rh * ck - p) + rl * ck) + r.lo * ck)
}

/// `a / d` for a positive `f64` `d` in one division (`<= 2^-104` relative error).
#[inline(always)]
fn div_f64_dd(a: Dd, d: f64) -> Dd {
    let inv = 1.0 / d;
    let q1 = a.hi * inv;
    let p = two_prod(q1, d);
    dd::fast_two_sum(q1, (((a.hi - p.hi) - p.lo) + a.lo) * inv)
}

/// `f_m` from `(f_0, eps_0)`, `(f_1, eps_1)` (`m >= 1`, `r = 1/x`), or `None` past [`LIM`].
fn forward(x: f64, r: Dd, f0: (Dd, f64), f1: (Dd, f64), m: u64) -> Option<Fwd> {
    let h = 0.5 * x;
    let jb = |t: f64| t.clamp(JFLOOR, 1.0);
    let (rh, rl) = dd::split(r.hi);
    let mut t = h; // (x/2)^k/k! at k = 1
    let (mut a, mut b) = (f0.0, f1.0);
    let mut s = f0.1 + f1.1;
    // An error in f_1 is anchored at 0 (Jb = 1), one in f_0 at 1.
    let mut sj = f1.1 + f0.1 * jb(t);
    for k in 1..m {
        let p = b.mul(mul_int_presplit(r, rh, rl, (2 * k) as f64));
        if !matches!(dd::abs(p.hi).partial_cmp(&LIM), Some(Ordering::Less | Ordering::Equal)) {
            return None;
        }
        let c = p.sub(a);
        let rho = U_STEP * (dd::abs(p.hi) + dd::abs(c.hi));
        s += rho;
        sj += rho * jb(t);
        t = t * h / (k + 1) as f64;
        a = b;
        b = c;
    }
    Some(Fwd { f: b, s, sj, jb: jb(t) })
}

/// Single-recurrence forward step with direct triangle-inequality error bound (`m >= 1`).
#[inline(always)]
fn forward_direct(r: Dd, f0: (Dd, f64), f1: (Dd, f64), m: u64) -> Option<(Dd, f64)> {
    let (rh, rl) = dd::split(r.hi);
    let inv_x = r.hi;
    let (mut a, mut b) = (f0.0, f1.0);
    let (mut ea, mut eb) = (f0.1, f1.1);
    for k in 1..m {
        let fk = (2 * k) as f64;
        let p = b.mul(mul_int_presplit(r, rh, rl, fk));
        if !matches!(dd::abs(p.hi).partial_cmp(&LIM), Some(Ordering::Less | Ordering::Equal)) {
            return None;
        }
        let c = p.sub(a);
        let ec = ((fk * inv_x) * eb + ea + U_STEP * (dd::abs(p.hi) + dd::abs(c.hi))) * SLK;
        a = b;
        b = c;
        ea = eb;
        eb = ec;
    }
    Some((b, eb))
}

/// The Casoratian bound on `|f_m − f̃_m|` given `ym >= |Y_m|` (module doc).
fn cas(x: f64, w: &Fwd, ym: f64) -> f64 {
    PI_2_UP * x * (ym * w.sj + (ym + w.jb) * w.jb * w.s) * SLK
}

/// The bound for the `Y` recurrence itself (`|Y_m| <= |ỹ_m| + E`: `E <= a + β·E`).
fn ybound(x: f64, w: &Fwd) -> Option<f64> {
    let beta = PI_2_UP * x * (w.sj + w.jb * w.s) * SLK;
    if !matches!(beta.partial_cmp(&E20), Some(Ordering::Less | Ordering::Equal)) {
        return None;
    }
    Some(cas(x, w, dd::abs(w.f.hi) * SLK) * 1.000_002)
}

/// The bounds `(ej, ey)` of a `J` and a `Y` recurrence to the same `m <= x`, tightened through
/// the modulus `M_m = (J_m² + Y_m²)^(1/2)`: by Cauchy-Schwarz `|Y_k·J_m − J_k·Y_m| <= M_k·M_m <=
/// M_m²` (`k <= m`), so each error is at most `(πx/2)·M_m²·S`. With `a = |J̃_m| + |Ỹ_m|` and
/// `c = (πx/2)·(S_J + S_Y)`, `M_m <= a + c·M_m²`; the given bounds cap `M_m` at `M0`, and when
/// `c·M0 <= 1/4` (below the large root `>= 1/(2c)`) and `u = 4ca <= 1/2`, `M_m` is at most the
/// small root `2a/(1 + √(1−u)) <= a·(1 + u)`. Otherwise the given bounds stand.
fn tight(x: f64, wj: &Fwd, wy: &Fwd, ej: f64, ey: f64) -> (f64, f64) {
    let (aj, ay) = (dd::abs(wj.f.hi) * SLK, dd::abs(wy.f.hi) * SLK);
    let m0 = ay + ey + (aj + ej).min(wj.jb);
    let c = PI_2_UP * x * (wj.s + wy.s) * SLK;
    let a = aj + ay;
    let u = 4.0 * c * a;
    if c * m0 > 0.25 || u > 0.5 || u.is_nan() || m0.is_nan() {
        return (ej, ey);
    }
    let mb = a * (1.0 + u) * SLK;
    let k = PI_2_UP * x * mb * mb * SLK;
    (ej.min(k * wj.s), ey.min(k * wy.s))
}

/// `1/x` in one division (within `2^-104` for `XMIN <= x <= XMAX`).
#[inline(always)]
fn recip(x: f64) -> Dd {
    let q1 = 1.0 / x;
    let p = two_prod(q1, x);
    dd::fast_two_sum(q1, ((1.0 - p.hi) - p.lo) * q1)
}

/// `[J0, J1, Y0, Y1]` at `x` with their bounds.
fn base(x: f64) -> Option<[(Dd, f64); 4]> {
    if x >= HANKEL {
        let (j0, y0, e0) = hankel_kernel(0, x);
        let (j1, y1, e1) = hankel_kernel(1, x);
        let b = |v: Dd, e: f64| (v, e + dd::abs(v.hi) * E95);
        return Some([b(j0, e0), b(j1, e1), b(y0, e0), b(y1, e1)]);
    }
    Some([kernel(0, x)?, kernel(1, x)?, kernel(2, x)?, kernel(3, x)?])
}

/// `Y_n(x)` as `(y, eps)` for `n >= 2`, `XMIN <= x <= XMAX`.
pub fn yn_kernel(n: u64, x: f64) -> Option<(Dd, f64)> {
    if n > MAX_STEPS {
        return None;
    }
    let r = recip(x);
    if (n as f64) <= x {
        // The oscillatory side: the `J` recurrence too, for the modulus bound ([`tight`]).
        let [j0, j1, y0, y1] = base(x)?;
        let wy = forward(x, r, y0, y1, n)?;
        let ey = ybound(x, &wy)?;
        let wj = forward(x, r, j0, j1, n)?;
        let ej = cas(x, &wj, dd::abs(wy.f.hi) * SLK + ey);
        return Some((wy.f, tight(x, &wj, &wy, ej, ey).1));
    }
    let w = forward(x, r, kernel(2, x)?, kernel(3, x)?, n)?;
    let e = ybound(x, &w)?;
    Some((w.f, e))
}

/// `J_n(x)` as `(y, eps, e)` (value `y·2^e`, bound `eps·2^e`) for `n >= 2`, `XMIN <= x <= XMAX`.
pub fn jn_kernel(n: u64, x: f64) -> Option<(Dd, f64, i32)> {
    if n > MAX_STEPS {
        return None;
    }
    if x * x <= (n + 1) as f64 {
        return Some(series(n, x));
    }
    let up = (n as f64) <= x;
    if !up && x > MAX_STEPS as f64 {
        return None;
    }
    let [j0, j1, y0, y1] = base(x)?;
    let r = recip(x);
    // x > √3 here, so ⌊x⌋ >= 1.
    // RANGE: x <= MAX_STEPS when !up (returned above); the disassembly keeps the conversion on
    // that branch (D-10.95 scan).
    let m = if up { n } else { x as u64 };
    let wj = forward(x, r, j0, j1, m)?;
    let wy = forward(x, r, y0, y1, m)?;
    let ey = ybound(x, &wy)?;
    let ej = cas(x, &wj, dd::abs(wy.f.hi) * SLK + ey);
    let ej = tight(x, &wj, &wy, ej, ey).0;
    if up {
        return Some((wj.f, ej, 0));
    }
    let (q, e, rel) = miller(x, r, n, m)?;
    let y = wj.f.mul(q);
    Some((y, (dd::abs(q.hi) * ej + dd::abs(y.hi) * (rel + E102)) * SLK, e))
}

/// `v_n/v_m` as `(q, e, rel)` (`q·2^e`, relative bound `rel`) by Miller's backward recurrence
/// stopping once truncation falls below `tol`, capped at `max_steps`.
fn miller_loop(x: f64, r: Dd, n: u64, m: u64, tol: f64, max_steps: u64) -> Option<(Dd, i32, f64)> {
    let q = |j: u64| x / ((2 * j) as f64 - x);
    let span = (n - m) as f64;
    let (mut p, mut top, mut qj) = (1.0f64, n, q(n));
    loop {
        let qn = q(top + 1);
        p *= qj * qn;
        if p * SLK * span <= tol {
            break;
        }
        top += 1;
        if top - m > max_steps {
            return None;
        }
        qj = qn;
    }
    let (rh, rl) = dd::split(r.hi);
    let (mut a, mut b) = (Dd::from(0.0), Dd::from(1.0)); // v_{k+1}, v_k at k = N
    let (mut scale, mut vn, mut sn) = (0i32, b, 0i32);
    let mut k = top;
    while k > m {
        let c = b.mul(mul_int_presplit(r, rh, rl, (2 * k) as f64)).sub(a);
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

/// Full-precision Miller backward recurrence (module doc), `x < m + 1 <= n`.
fn miller(x: f64, r: Dd, n: u64, m: u64) -> Option<(Dd, i32, f64)> {
    miller_loop(x, r, n, m, E110, MAX_STEPS)
}

/// `(x/2)^n / n!` as `(q, e)` (`q·2^e`) shared by [`series`] and [`series_quick`].
fn series_prefix(n: u64, x: f64) -> (Dd, i32) {
    let h = 0.5 * x;
    let he = expo(h);
    let hm = h * dd::pow2(-he);
    let (mut num, mut den, mut e) = (Dd::from(1.0), Dd::from(1.0), he * n as i32);
    for k in 1..=n {
        num = num.mul_f64(hm);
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
    (num.div(den), e)
}

/// Evaluate `Σ_{k=0..=kk} (−z)^k / (k!·(n+1)_k)` using plain `f64` for `k >= dd_cut` and 1-div DD
/// for `k < dd_cut`, returning `(s, kk)`.
fn series_sum(n: u64, x: f64, tol: f64, dd_cut: u64) -> (Dd, u64) {
    let zf = x * x * 0.25;
    let (mut t, mut kk) = (1.0f64, 0u64);
    loop {
        let nt = t * zf / ((kk + 1) * (n + kk + 1)) as f64;
        if nt < tol {
            break;
        }
        t = nt;
        kk += 1;
    }
    // z exact: kk >= 1 only when x² >= 2^-106.
    let z = two_prod(x, x).scale(0.25);
    let mut sf = 1.0f64;
    let mut k = kk;
    while k >= dd_cut {
        sf = 1.0 - zf * sf / (k * (n + k)) as f64;
        k -= 1;
    }
    let mut s = Dd::from(sf);
    while k >= 1 {
        s = Dd::from(1.0).sub(div_f64_dd(z.mul(s), (k * (n + k)) as f64));
        k -= 1;
    }
    (s, kk)
}

/// `J_n(x)` for `x² <= n + 1` by the power series (module doc), as in [`jn_kernel`].
fn series(n: u64, x: f64) -> (Dd, f64, i32) {
    let (pref, e) = series_prefix(n, x);
    let (s, kk) = series_sum(n, x, E108, 14);
    let y = pref.mul(s);
    let rel = (2 * n + 3) as f64 * E103 + (kk as f64 * E100 + E107) * 1.34;
    (y, dd::abs(y.hi) * rel * SLK, e)
}

/// Tier-1 quick power series for `jn` (`x² <= n + 1`, `n <= QUICK_MAX_N`): evaluates `k >= 8` in
/// plain `f64` (`|t_8| <= 2^-31.3`) and `k = 1..7` in 1-div DD (`rel <= 2^-68`).
// TIER(special::jn_accurate): Tier-1 quick series for jn; cbench_libm jn
fn series_quick(n: u64, x: f64) -> (Dd, f64, i32) {
    let (pref, e) = series_prefix(n, x);
    let (s, _) = series_sum(n, x, E72, 8);
    let y = pref.mul(s);
    let rel = (2 * n + 4) as f64 * E103 + E68;
    (y, dd::abs(y.hi) * rel * SLK, e)
}

/// Tier-1 quick `jn(m, ax)` (`m >= 2`): skips `Y0/Y1` and the second recurrence using
/// [`table_kernel_pair_quick`] + [`forward_direct`], [`series_quick`], or quick Miller.
// TIER(special::jn_accurate): Tier-1 single-recurrence quick jn; cbench_libm jn
fn jn_quick(m: u64, ax: f64, neg: bool, mode: Rounding) -> Option<(f64, Status)> {
    if m > QUICK_MAX_N {
        return None;
    }
    let (y, eps, e) = if ax * ax <= (m + 1) as f64 {
        series_quick(m, ax)
    } else if (SMALL..HANKEL).contains(&ax) {
        let [j0, j1] = table_kernel_pair_quick(0, ax);
        let r = recip(ax);
        if (m as f64) <= ax {
            let (f, ef) = forward_direct(r, j0, j1, m)?;
            (f, ef, 0)
        } else {
            // RANGE: ax < m <= QUICK_MAX_N here.
            let base_m = ax as u64;
            let (jm, ejm) = forward_direct(r, j0, j1, base_m)?;
            let (q, e, rel) = miller_loop(ax, r, m, base_m, E70, QUICK_MAX_N)?;
            let y = jm.mul(q);
            (y, (dd::abs(q.hi) * ejm + dd::abs(y.hi) * (rel + E102)) * SLK, e)
        }
    } else {
        return None;
    };
    near64(if neg { y.neg() } else { y }, eps, e, mode)
}

/// Tier-1 quick `yn(m, x)` (`m >= 2`, `2^-5 <= x < 32`): skips `J0/J1` and the second recurrence
/// using [`table_kernel_pair_quick`] + [`forward_direct`].
// TIER(special::yn_accurate): Tier-1 single-recurrence quick yn; cbench_libm yn
fn yn_quick(m: u64, x: f64, flip: bool, mode: Rounding) -> Option<(f64, Status)> {
    if m > QUICK_MAX_N || !(SMALL..HANKEL).contains(&x) {
        return None;
    }
    let [y0, y1] = table_kernel_pair_quick(2, x);
    let r = recip(x);
    let (y, eps) = forward_direct(r, y0, y1, m)?;
    near64(if flip { y.neg() } else { y }, eps, 0, mode)
}

/// Plain-`f64` value `v ± eps` rounded to normal `float` in `mode`, or `None`.
#[inline(always)]
fn near32_f64(v: f64, eps: f64, mode: Rounding) -> Option<(f32, Status)> {
    let av = dd::abs(v);
    if eps.partial_cmp(&av) != Some(Ordering::Less)
        || !(f64::from(f32::MIN_POSITIVE)..=f64::from(f32::MAX)).contains(&av)
    {
        return None;
    }
    let inv_ulp = f64::from_bits(0x8320_0000_0000_0000u64.wrapping_sub(av.to_bits() & 0x7ff0_0000_0000_0000));
    let d = eps * inv_ulp;
    if d.partial_cmp(&67_108_864.0) != Some(Ordering::Less) {
        return None;
    }
    // RANGE: 0 <= d < 2^26 (NaN and larger returned above).
    let r = fast32::round(v, d as u64 + 2, mode)?;
    Some((r, Status::flags(Flags::INEXACT).hw(Flags::INEXACT)))
}

/// Plain-`f64` forward recurrence with triangle-inequality error bound for `jnf_quick`/`ynf_quick`.
#[inline(always)]
fn forward_f64(inv_x: f64, f0: (f64, f64), f1: (f64, f64), m: u64) -> Option<(f64, f64)> {
    let (mut a, mut b) = (f0.0, f1.0);
    let (mut ea, mut eb) = (f0.1, f1.1);
    for k in 1..m {
        let ck = (2 * k) as f64 * inv_x;
        let p = b * ck;
        let c = p - a;
        if !(-1e300..1e300).contains(&c) {
            return None;
        }
        let ec = (ck * eb + ea + 4.0 * U53 * (dd::abs(p) + dd::abs(c))) * (1.0 + 16.0 * U53);
        a = b;
        b = c;
        ea = eb;
        eb = ec;
    }
    Some((b, eb))
}

/// Plain-`f64` series for `jnf_quick` (`xd² <= m + 1`, `m <= 60`).
fn jnf_series_f64(m: u64, ax: f32, xd: f64) -> Option<(f64, f64)> {
    let eb = (ax.to_bits() >> 23) as i32;
    if m > 60 || m * u64::from((128 - eb).max(0) as u32) > 900 {
        return None;
    }
    let h = 0.5 * xd;
    let mut pref = 1.0f64;
    for k in 1..=m {
        pref = pref * h / k as f64;
    }
    let zf = xd * xd * 0.25;
    let (mut t, mut kk) = (1.0f64, 0u64);
    loop {
        let nt = t * zf / ((kk + 1) * (m + kk + 1)) as f64;
        if nt < E56 {
            break;
        }
        t = nt;
        kk += 1;
    }
    let mut s = 1.0f64;
    for k in (1..=kk).rev() {
        s = 1.0 - zf * s / (k * (m + k)) as f64;
    }
    let v = pref * s;
    let e = dd::abs(v) * ((2 * m + 4 * kk + 12) as f64 * U53) + dd::abs(pref) * (2.0 * E56);
    Some((v, e))
}

/// Plain-`f64` Miller backward recurrence for `jnf_quick` (`xd < m <= QUICK_MAX_N`).
fn jnf_miller_f64(m: u64, ax: f32, xd: f64) -> Option<(f64, f64)> {
    // RANGE: xd < m <= QUICK_MAX_N here.
    let base_m = xd as u64;
    let [j0, j1] = fast32::bessel_core_pair(0, ax)?;
    let inv_x = 1.0 / xd;
    let (jm, ejm) = forward_f64(inv_x, j0, j1, base_m)?;
    let q = |j: u64| xd / ((2 * j) as f64 - xd);
    let span = (m - base_m) as f64;
    let (mut p, mut top, mut qj) = (1.0f64, m, q(m));
    loop {
        let qn = q(top + 1);
        p *= qj * qn;
        if p * SLK * span <= E58 {
            break;
        }
        top += 1;
        if top - base_m > QUICK_MAX_N {
            return None;
        }
        qj = qn;
    }
    let (mut va, mut vb, mut scale, mut vn, mut sn) = (0.0f64, 1.0f64, 0i32, 1.0f64, 0i32);
    let mut k = top;
    while k > base_m {
        let vc = vb * ((2 * k) as f64 * inv_x) - va;
        va = vb;
        vb = vc;
        k -= 1;
        if dd::abs(vb) > P400 {
            va *= M500;
            vb *= M500;
            scale += 500;
        }
        if k == m {
            vn = vb;
            sn = scale;
        }
    }
    if sn - scale < -200 {
        return None;
    }
    let qv = (vn / vb) * dd::pow2(sn - scale);
    let y = jm * qv;
    let rel = 1.05 * (span * (top + 1 - base_m) as f64 * 4.0 * U53 + span * p * SLK) + 2.0 * U53;
    Some((y, (dd::abs(qv) * ejm + dd::abs(y) * (rel + 2.0 * U53)) * 1.02))
}

/// Plain-`f64` Ziv first tier for `jnf(m, x)` (`m >= 2`, normal `x`): series, forward, or Miller
/// on [`fast32::bessel_core_pair`], falling back to `Dd` [`jn_kernel`] on `None`.
// TIER(special::jn_accurate): plain-f64 first tier for jnf; cbench_libm jnf
fn jnf_quick(m: u64, x: f32, neg: bool, mode: Rounding) -> Option<(f32, Status)> {
    if m > QUICK_MAX_N {
        return None;
    }
    let ax = x.abs();
    let xd = f64::from(ax);
    let (val, eps) = if xd * xd <= (m + 1) as f64 {
        jnf_series_f64(m, ax, xd)?
    } else if (m as f64) <= xd {
        let [j0, j1] = fast32::bessel_core_pair(0, ax)?;
        forward_f64(1.0 / xd, j0, j1, m)?
    } else {
        jnf_miller_f64(m, ax, xd)?
    };
    near32_f64(if neg { -val } else { val }, eps, mode)
}

/// Plain-`f64` Ziv first tier for `ynf(m, x)` (`m >= 2`, normal positive `x`): forward recurrence
/// on [`fast32::bessel_core_pair`], falling back to `Dd` [`yn_kernel`] on `None`.
// TIER(special::yn_accurate): plain-f64 first tier for ynf; cbench_libm ynf
fn ynf_quick(m: u64, x: f32, flip: bool, mode: Rounding) -> Option<(f32, Status)> {
    if m > QUICK_MAX_N {
        return None;
    }
    let [y0, y1] = fast32::bessel_core_pair(2, x)?;
    let (val, eps) = forward_f64(1.0 / f64::from(x), y0, y1, m)?;
    near32_f64(if flip { -val } else { val }, eps, mode)
}

/// `(y ± eps)·2^e` correctly rounded to `double` in `mode`, or `None`: the rounding test.
pub fn near64(y: Dd, eps: f64, e: i32, mode: Rounding) -> Option<(f64, Status)> {
    if eps.partial_cmp(&dd::abs(y.hi)) != Some(Ordering::Less) {
        return None;
    }
    let neg = y.hi < 0.0;
    let (ya, md) = if neg { (y.neg(), mirrored(mode)) } else { (y, mode) };
    let k = expo(ya.hi);
    let s = dd::pow2(-k);
    let m = e + k;
    if m < -1080 {
        // Below 4·2^-1080: under half the least subnormal.
        return Some(crate::elem::underflow::<f64>(neg, mode));
    }
    let (v, st) = fast64::settle(ya.scale(s), eps * s, m, md)?;
    Some((if neg { -v } else { v }, st))
}

/// `(y ± eps)·2^e` correctly rounded to a normal `float` in `mode`, or `None`.
pub fn near32(y: Dd, eps: f64, e: i32, mode: Rounding) -> Option<(f32, Status)> {
    if eps.partial_cmp(&dd::abs(y.hi)) != Some(Ordering::Less) {
        return None;
    }
    let k = expo(y.hi) + e;
    if !(-126..=127).contains(&k) {
        return None;
    }
    let s = dd::pow2(e);
    let (v, lo) = (y.hi * s, y.lo * s);
    let ulp = dd::pow2(k - 52);
    // The error in f64 units of `v`, rounded up (truncation plus 2: no `ceil` in core).
    let d = (dd::abs(lo) + eps * s) / ulp;
    if d.partial_cmp(&67_108_864.0) != Some(Ordering::Less) {
        return None;
    }
    // RANGE: 0 <= d < 2^26 (NaN and larger returned above).
    let r = fast32::round(v, d as u64 + 2, mode)?;
    Some((r, Status::flags(Flags::INEXACT).hw(Flags::INEXACT)))
}

/// The order's magnitude and whether `(−1)^n` flips the sign for `n < 0`.
fn order(n: i32) -> (u64, bool) {
    let m = u64::from(n.unsigned_abs());
    (m, m % 2 == 1 && n < 0)
}

/// `jn(n, x)` (`J_{−n} = (−1)^n·J_n`, `J_n(−x) = (−1)^n·J_n(x)`), or `None`.
pub fn jn(n: i32, x: f64, mode: Rounding) -> Option<(f64, Status)> {
    if !x.is_finite() || x == 0.0 {
        return None;
    }
    let (m, flip) = order(n);
    match m {
        0 => super::j0(x, mode),
        1 => super::j1(if flip { -x } else { x }, mode),
        _ => {
            let ax = dd::abs(x);
            if !(XMIN..=XMAX).contains(&ax) {
                return None;
            }
            let neg = flip != (m % 2 == 1 && x < 0.0);
            if let Some(res) = jn_quick(m, ax, neg, mode) {
                return Some(res);
            }
            let (y, eps, e) = jn_kernel(m, ax)?;
            near64(if neg { y.neg() } else { y }, eps, e, mode)
        }
    }
}

/// `yn(n, x)` for `x > 0` (`Y_{−n} = (−1)^n·Y_n`), or `None`.
pub fn yn(n: i32, x: f64, mode: Rounding) -> Option<(f64, Status)> {
    if x.partial_cmp(&0.0) != Some(Ordering::Greater) || !x.is_finite() {
        return None;
    }
    let (m, flip) = order(n);
    match m {
        0 => super::y0(x, mode),
        1 if flip => super::y1(x, mirrored(mode)).map(|(v, st)| (-v, st)),
        1 => super::y1(x, mode),
        _ => {
            if !(XMIN..=XMAX).contains(&x) {
                return None;
            }
            if let Some(res) = yn_quick(m, x, flip, mode) {
                return Some(res);
            }
            let (y, eps) = yn_kernel(m, x)?;
            near64(if flip { y.neg() } else { y }, eps, 0, mode)
        }
    }
}

/// `jnf(n, x)` through the plain-`f64` quick tier, falling back to `Dd` [`jn_kernel`], or `None`.
/// (`special::jn` sends orders 0 and ±1 this refuses to `j0f` and `j1f`, for their large band.)
pub fn jnf(n: i32, x: f32, mode: Rounding) -> Option<(f32, Status)> {
    if !x.is_normal() {
        return None;
    }
    let (m, flip) = order(n);
    match m {
        0 => fast32::eval(Fast::J0, x, mode),
        1 => fast32::eval(Fast::J1, if flip { -x } else { x }, mode),
        _ => {
            let neg = flip != (m % 2 == 1 && x < 0.0);
            if let Some(res) = jnf_quick(m, x, neg, mode) {
                return Some(res);
            }
            let (y, eps, e) = jn_kernel(m, f64::from(x.abs()))?;
            near32(if neg { y.neg() } else { y }, eps, e, mode)
        }
    }
}

/// `ynf(n, x)` through the plain-`f64` quick tier, falling back to `Dd` [`yn_kernel`], or `None`.
/// (`special::yn` sends orders 0 and ±1 this refuses to `y0f` and `y1f`.)
pub fn ynf(n: i32, x: f32, mode: Rounding) -> Option<(f32, Status)> {
    if !x.is_normal() || x.is_sign_negative() {
        return None;
    }
    let (m, flip) = order(n);
    match m {
        0 => fast32::eval(Fast::Y0, x, mode),
        1 if flip => fast32::eval(Fast::Y1, x, mirrored(mode)).map(|(v, st)| (-v, st)),
        1 => fast32::eval(Fast::Y1, x, mode),
        _ => {
            if let Some(res) = ynf_quick(m, x, flip, mode) {
                return Some(res);
            }
            let (y, eps) = yn_kernel(m, f64::from(x))?;
            near32(if flip { y.neg() } else { y }, eps, 0, mode)
        }
    }
}
