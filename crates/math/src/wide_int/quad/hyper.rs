//! The integer fixed-point first tier of the binary128 hyperbolic and inverse hyperbolic
//! functions (spec §10.3, D-10.52): `sinh`, `cosh`, `tanh`, `asinh`, `acosh`, `atanh`, composed
//! from the 192-bit `QVal` kernels of [`super::explog`], [`super::div3`], and
//! [`super::arc::root3`].
//!
//! Relative error bounds before the single rounding test:
//! * `sinh`: `(u + u/(1 + u))/2`, `u = expm1(|x|)` (`e^|x|/2` for `|x| >= 128`): `< 2^-141.3`,
//!   rounded with `B_EXPM1 = 138`.
//! * `cosh`: `(e^|x| + e^-|x|)/2` (`e^|x|/2` for `|x| >= 128`): `< 2^-149.9`, `B = 140`.
//! * `tanh`: `u/(u + 2)`, `u = expm1(2|x|)`: `< 2^-141.3`, `B_EXPM1 = 138`.
//! * `asinh`: `ln1p(|x| + x^2/(1 + √(1 + x^2)))`: `< 2^-145.7`, `B = 140`.
//! * `acosh`: `ln1p(t + √(t(2 + t)))`, `t = x − 1` exact below `2^192`: `< 2^-145.7`, `B = 140`.
//! * `atanh`: `ln1p(2|x|/(1 − |x|))/2`, `1 − |x|` exact above `2^-15`: `< 2^-145.7`, `B = 140`.

use super::explog::{
    ERR, ERR_EXPM1, QVal, add_pos_q, div_q, exp_q_wide, expm1_q_wide, ln1p_q, mul_q, normalize,
    round_exp_signed, sqrt_q, unpack_f128,
};
use super::{ONE, W3, round_within};
use crate::float::{Float, Num};
use crate::status::{Rounding, Status};

/// `sinh(x)` for finite nonzero `|x| >= 2^-58` (`|x| < 11400`).
pub(crate) fn sinh<F: Float>(n: &Num, mode: Rounding) -> Option<(F, Status)> {
    if F::PREC != 113 || F::EXPLICIT {
        return None;
    }
    let r = sinh_kernel(n)?;
    round_exp_signed::<F>(n.neg, r.m, r.e, mode, ERR_EXPM1)
}

/// `cosh(x)` for finite nonzero `|x| >= 2^-58` (`|x| < 11400`).
pub(crate) fn cosh<F: Float>(n: &Num, mode: Rounding) -> Option<(F, Status)> {
    if F::PREC != 113 || F::EXPLICIT {
        return None;
    }
    let r = cosh_kernel(n)?;
    round_exp_signed::<F>(false, r.m, r.e, mode, ERR)
}

/// `tanh(x)` for finite nonzero `2^-58 <= |x| < 41`.
pub(crate) fn tanh<F: Float>(n: &Num, mode: Rounding) -> Option<(F, Status)> {
    if F::PREC != 113 || F::EXPLICIT {
        return None;
    }
    let r = tanh_kernel(n)?;
    round_within::<F>(n.neg, r.m, r.e, mode, ERR_EXPM1)
}

/// `asinh(x)` for finite nonzero `|x| >= 2^-58`, seeded by `hw`.
pub(crate) fn asinh<F: Float>(n: &Num, mode: Rounding, hw: impl Fn(f64) -> f64) -> Option<(F, Status)> {
    if F::PREC != 113 || F::EXPLICIT {
        return None;
    }
    let r = asinh_kernel(n, hw)?;
    round_within::<F>(n.neg, r.m, r.e, mode, ERR)
}

/// `acosh(x)` for finite `x > 1`, seeded by `hw`.
pub(crate) fn acosh<F: Float>(n: &Num, mode: Rounding, hw: impl Fn(f64) -> f64) -> Option<(F, Status)> {
    if F::PREC != 113 || F::EXPLICIT {
        return None;
    }
    let r = acosh_kernel(n, hw)?;
    round_within::<F>(false, r.m, r.e, mode, ERR)
}

/// `atanh(x)` for finite `2^-58 <= |x| < 1`.
pub(crate) fn atanh<F: Float>(n: &Num, mode: Rounding) -> Option<(F, Status)> {
    if F::PREC != 113 || F::EXPLICIT {
        return None;
    }
    let r = atanh_kernel(n)?;
    round_within::<F>(n.neg, r.m, r.e, mode, ERR)
}

fn sinh_kernel(n: &Num) -> Option<QVal> {
    let (m, e) = unpack_f128(n)?;
    let a = QVal::from_norm(false, m, e);
    if e + 112 >= 7 {
        // |x| >= 128: e^(-2|x|) < 2^-369, so sinh(|x|) = e^|x|/2 to well beyond 192 bits.
        return Some(exp_q_wide(a)?.ldexp(-1).signed(n.neg));
    }
    let u = expm1_q_wide(a)?;
    let q = div_q(u, add_pos_q(u, QVal::ONE));
    Some(add_pos_q(u, q).ldexp(-1).signed(n.neg))
}

fn cosh_kernel(n: &Num) -> Option<QVal> {
    let (m, e) = unpack_f128(n)?;
    let a = QVal::from_norm(false, m, e);
    let ex = exp_q_wide(a)?;
    if e + 112 >= 7 {
        return Some(ex.ldexp(-1));
    }
    let inv = div_q(QVal::ONE, ex);
    Some(add_pos_q(ex, inv).ldexp(-1))
}

fn tanh_kernel(n: &Num) -> Option<QVal> {
    let (m, e) = unpack_f128(n)?;
    let u = expm1_q_wide(QVal::from_norm(false, m, e).ldexp(1))?;
    Some(div_q(u, add_pos_q(u, QVal::TWO)).signed(n.neg))
}

fn asinh_kernel(n: &Num, hw: impl Fn(f64) -> f64) -> Option<QVal> {
    let (m, e) = unpack_f128(n)?;
    let a = QVal::from_norm(false, m, e);
    let a2 = mul_q(a, a);
    let s = sqrt_q(add_pos_q(a2, QVal::ONE), hw);
    let q = div_q(a2, add_pos_q(s, QVal::ONE));
    Some(ln1p_q(add_pos_q(a, q))?.signed(n.neg))
}

/// `x − 1` for `x = m·2^e > 1`, `m` in `[2^112, 2^113)` (exact for `x < 2^192`, else `2^-192`).
fn minus_one_q(m: u128, e: i32) -> Option<QVal> {
    if e < -112 {
        return None;
    }
    if e <= 0 {
        let diff = m.checked_sub(1u128 << (-e)).filter(|&d| d != 0)?;
        let lz = diff.leading_zeros();
        return Some(QVal { neg: false, m: W3 { h: diff << lz, l: 0 }, e: e - 64 - lz as i32 });
    }
    if e <= 79 {
        let diff = W3 { h: m << 15, l: 0 }.sub(W3 { h: 0, l: 1 }.shl_any((79 - e) as u32));
        let (dn, l) = normalize(diff);
        return Some(QVal { neg: false, m: dn, e: e - 79 - l as i32 });
    }
    Some(QVal::from_norm(false, m, e))
}

fn acosh_kernel(n: &Num, hw: impl Fn(f64) -> f64) -> Option<QVal> {
    if n.neg {
        return None;
    }
    let (m, e) = unpack_f128(n)?;
    let t = minus_one_q(m, e)?;
    let s = sqrt_q(mul_q(t, add_pos_q(t, QVal::TWO)), hw);
    ln1p_q(add_pos_q(t, s))
}

/// `1 − |x|` for `0 < |x| = m·2^e < 1`, `m` in `[2^112, 2^113)` (exact for `|x| >= 2^-15`).
fn one_minus_q(m: u128, e: i32) -> Option<QVal> {
    if e > -113 {
        return None;
    }
    if e >= -127 {
        let diff = (1u128 << (-e)).checked_sub(m).filter(|&d| d != 0)?;
        let lz = diff.leading_zeros();
        return Some(QVal { neg: false, m: W3 { h: diff << lz, l: 0 }, e: e - 64 - lz as i32 });
    }
    let ax_191 = W3 { h: m << 15, l: 0 }.shr((-e - 112) as u32);
    let (dn, l) = normalize(ONE.sub(ax_191));
    Some(QVal { neg: false, m: dn, e: -191 - l as i32 })
}

fn atanh_kernel(n: &Num) -> Option<QVal> {
    let (m, e) = unpack_f128(n)?;
    let om = one_minus_q(m, e)?;
    let q = div_q(QVal::from_norm(false, m, e), om).ldexp(1);
    Some(ln1p_q(q)?.ldexp(-1).signed(n.neg))
}

#[cfg(test)]
mod tests {
    // Spec clause: §10.3 (_Float128 sinhf128/coshf128/tanhf128/asinhf128/acoshf128/atanhf128
    // correctly rounded in the four directions, D-10.19).
    use super::super::super::arc::soft_sqrt;
    use super::super::super::tests::{MODES, Rng, Tally};
    use super::super::explog::{B, B_EXPM1};
    use super::super::tests::value;
    use super::*;
    use crate::float::{F128, Kind};
    use crate::mp::{self, Mp};

    fn fin(neg: bool, sig: u128, exp: i32) -> Num {
        Num { neg, kind: Kind::Finite, sig, exp }
    }

    fn r128(g: &mut Rng) -> u128 {
        (u128::from(g.next()) << 64) | u128::from(g.next())
    }

    fn rand_band(g: &mut Rng, lo: i32, hi: i32, allow_neg: bool) -> Num {
        let top = lo + (g.next() % (hi - lo + 1) as u64) as i32;
        let sig = (r128(g) >> 15) | (1 << 112);
        fin(allow_neg && (g.next() & 1 != 0), sig, top - 112)
    }

    fn verify(
        want: Mp,
        approx: Option<QVal>,
        bound_bits: u32,
        eval_fn: impl Fn(Rounding) -> Option<(F128, Status)>,
        tally: &mut Tally,
        label: &str,
    ) {
        assert!(approx.is_some(), "{label}: kernel returned None");
        if let Some(r) = approx {
            let rel = value(r.neg, r.m, r.e).sub(want).div(want).to_f64().abs();
            assert!(rel < (-f64::from(bound_bits)).exp2(), "{label}: error 2^{:.2}", rel.log2());
            tally.worst = tally.worst.max(rel);
        }
        for mode in MODES {
            tally.calls += 1;
            match eval_fn(mode) {
                Some(got) => assert_eq!(got, mp::round::<F128>(want, mode), "{label} {mode:?}"),
                None => tally.undecided += 1,
            }
        }
    }

    #[test]
    fn sinh_cosh_tanh_agree_with_mp() {
        let mut g = Rng(0x6a09_e667_f3bc_c908);
        let (mut ts, mut tc, mut tt) = (Tally::default(), Tally::default(), Tally::default());
        for &(lo, hi) in &[(-58, -10), (-9, -1), (0, 6), (7, 13)] {
            for _ in 0..80 {
                let n = rand_band(&mut g, lo, hi, true);
                if n.top() == 13 && n.sig > (11356u128 << 99) {
                    continue;
                }
                let a = Mp::from_u128(false, n.sig, i64::from(n.exp));
                let (s, c) = mp::sinh_cosh(a);
                let ws = if n.neg { s.neg() } else { s };
                verify(ws, sinh_kernel(&n), B_EXPM1, |m| sinh::<F128>(&n, m), &mut ts, "sinh");
                verify(c, cosh_kernel(&n), B, |m| cosh::<F128>(&n, m), &mut tc, "cosh");
                if n.top() <= 4 || (n.top() == 5 && n.sig < (40u128 << 107)) {
                    let wt = s.div(c);
                    let wt = if n.neg { wt.neg() } else { wt };
                    verify(wt, tanh_kernel(&n), B_EXPM1, |m| tanh::<F128>(&n, m), &mut tt, "tanh");
                }
            }
        }
        // Overflow boundary for sinh and cosh (|x| near 11357).
        for sig in [11356u128 << 99, 11357u128 << 99, 11358u128 << 99] {
            for neg in [false, true] {
                let n = fin(neg, sig, -99);
                let a = Mp::from_u128(false, n.sig, i64::from(n.exp));
                let (s, c) = mp::sinh_cosh(a);
                let ws = if neg { s.neg() } else { s };
                verify(ws, sinh_kernel(&n), B_EXPM1, |m| sinh::<F128>(&n, m), &mut ts, "sinh edge");
                verify(c, cosh_kernel(&n), B, |m| cosh::<F128>(&n, m), &mut tc, "cosh edge");
            }
        }
        for (name, t) in [("sinh", ts), ("cosh", tc), ("tanh", tt)] {
            assert!(t.undecided * 100 <= t.calls, "{name}: {} of {} undecided", t.undecided, t.calls);
        }
    }

    #[test]
    fn asinh_acosh_atanh_agree_with_mp() {
        let mut g = Rng(0xbb67_ae85_84ca_a73b);
        let one = Mp::from_i64(1);
        let two = Mp::from_i64(2);
        let (mut ta, mut tc, mut tt) = (Tally::default(), Tally::default(), Tally::default());
        for &(lo, hi) in &[(-58, -10), (-9, 0), (1, 100), (101, 16383)] {
            for _ in 0..80 {
                let n = rand_band(&mut g, lo, hi, true);
                let a = Mp::from_u128(false, n.sig, i64::from(n.exp));
                let a2 = a.sqr();
                let w = mp::ln1p(a.add(a2.div(one.add(one.add(a2).sqrt()))));
                let w = if n.neg { w.neg() } else { w };
                verify(w, asinh_kernel(&n, soft_sqrt), B, |m| asinh::<F128>(&n, m, soft_sqrt), &mut ta, "asinh");
            }
        }
        for &(lo, hi) in &[(0, 10), (11, 192), (193, 16383)] {
            for _ in 0..80 {
                let mut n = rand_band(&mut g, lo, hi, false);
                if n.top() == 0 && n.sig == (1 << 112) {
                    n.sig += 1;
                }
                let v = Mp::from_u128(false, n.sig, i64::from(n.exp));
                let t = v.sub(one);
                let w = mp::ln1p(t.add(t.mul(two.add(t)).sqrt()));
                verify(w, acosh_kernel(&n, soft_sqrt), B, |m| acosh::<F128>(&n, m, soft_sqrt), &mut tc, "acosh");
            }
        }
        // acosh near 1 and around 2^113 / 2^192 boundaries.
        for (sig, exp) in [
            ((1u128 << 112) + 1, -112),
            ((1u128 << 112) + 3, -112),
            ((1u128 << 112) + (1 << 50), -112),
            ((1u128 << 113) - 1, 0),
            (1u128 << 112, 1),
            (1u128 << 112, 79),
            (1u128 << 112, 80),
            ((1u128 << 113) - 1, 16271),
        ] {
            let n = fin(false, sig, exp);
            let v = Mp::from_u128(false, n.sig, i64::from(n.exp));
            let t = v.sub(one);
            let w = mp::ln1p(t.add(t.mul(two.add(t)).sqrt()));
            verify(w, acosh_kernel(&n, soft_sqrt), B, |m| acosh::<F128>(&n, m, soft_sqrt), &mut tc, "acosh edge");
        }
        for &(lo, hi) in &[(-58, -16), (-15, -1)] {
            for _ in 0..100 {
                let n = rand_band(&mut g, lo, hi, true);
                let a = Mp::from_u128(false, n.sig, i64::from(n.exp));
                let w = mp::ln1p(a.ldexp(1).div(one.sub(a))).ldexp(-1);
                let w = if n.neg { w.neg() } else { w };
                verify(w, atanh_kernel(&n), B, |m| atanh::<F128>(&n, m), &mut tt, "atanh");
            }
        }
        // atanh near +-1 and +-2^-15 boundary.
        for (sig, exp) in [
            ((1u128 << 113) - 1, -113),
            ((1u128 << 113) - 5, -113),
            (1u128 << 112, -127),
            ((1u128 << 113) - 1, -128),
            (1u128 << 112, -170),
        ] {
            for neg in [false, true] {
                let n = fin(neg, sig, exp);
                let a = Mp::from_u128(false, n.sig, i64::from(n.exp));
                let w = mp::ln1p(a.ldexp(1).div(one.sub(a))).ldexp(-1);
                let w = if neg { w.neg() } else { w };
                verify(w, atanh_kernel(&n), B, |m| atanh::<F128>(&n, m), &mut tt, "atanh edge");
            }
        }
        for (name, t) in [("asinh", ta), ("acosh", tc), ("atanh", tt)] {
            assert!(t.undecided * 100 <= t.calls, "{name}: {} of {} undecided", t.undecided, t.calls);
        }
    }
}
