//! The integer fixed-point first tier of the binary128 exponentials and logarithms (spec §10.3,
//! D-10.52): `e^x`, `2^x`, `10^x`, `e^x − 1`, `ln x`, `log2 x`, `log10 x` and `ln(1 + x)` in
//! three 64-bit limbs (192 bits), rounded by the test of [`super::round_within`]. Every kernel's
//! relative error is below `2^-150` (`exp`, `exp2`, `exp10`, `log`, `log2`, `log10`), `2^-146`
//! (`log1p`), or `2^-141.4` (`expm1`); the rounding test uses `B = 140` (`B = 138` for `expm1`).
//! Undecided operands return `None` and fall back to the 384-bit route.
//!
//! Shared building blocks (`QVal`, `exp_q_wide`, `expm1_q_wide`, `ln_w3`, `ln1p_q`, `mul_q`,
//! `add_pos_q`, `div_q`, `sqrt_q`, `round_exp_signed`) also serve [`super::hyper`] and
//! [`super::pow_cbrt`].
//!
//! Method. Tang's table methods (ACM TOMS 15(2), 1989; 16(4), 1990), the two-step multiplicative
//! log reduction of Wong and Goto (IEEE TC 43(3), 1994), and fixed-point Horner evaluation (Brent
//! and Zimmermann, Modern Computer Arithmetic, 2010). Constants are pinned against the 384-bit
//! arithmetic in `constants_are_the_rounded_values`.

use super::arc::root3;
use super::{ONE, W3, div3, mul32, mulhi3, round_within};
use crate::coeffs::tables::{
    WI_C1, WI_C2, WI_C_10, WI_C_E, WI_E3, WI_E4, WI_E9, WI_E10, WI_EXP2T, WI_G3, WI_L, WI_L1, WI_L2, WI_LN2_113,
    WQ_E5, WQ_E6, WQ_E7, WQ_E11, WQ_E12, WQ_EXP2T_LO, WQ_G5, WQ_G6, WQ_G7, WQ_G9, WQ_G10, WQ_G11, WQ_L_LO, WQ_L1_LO,
    WQ_L2_LO, WQ_LN2_LO,
};
use crate::float::{self, Exact, Float, Kind, Num};
use crate::status::{Rounding, Status};
use crate::wide_dd::Kernel;
use crate::wide_int::{M64, mul_wide, mulhi, mulhi64};

/// Main rounding bound exponent: kernels within `2^-145` relative use `B = 140`.
pub(super) const B: u32 = 140;
/// Rounding test margin in units of the 192-bit significand's last place for `B = 140`.
pub(super) const ERR: u128 = (1 << (192 - B)) + 16;
/// Rounding bound exponent for `expm1` and its hyperbolic consumers (`< 2^-141.3` proved).
pub(super) const B_EXPM1: u32 = 138;
/// Rounding test margin in units of the 192-bit significand's last place for `B = 138`.
pub(super) const ERR_EXPM1: u128 = (1 << (192 - B_EXPM1)) + 16;

/// `1/13!`, units `2^-96`.
const WQ_E13: u64 = 0xb092309d43684be5;
/// `1/8!`, units `2^-143`.
const WQ_E8: u128 = 0xd00d00d00d00d00d00d00d00d00d00d0;
/// `ln 10`, units `2^-190`.
const LN10_W3: W3 = W3 { h: 0x935d8dddaaa8ac16ea56d62b82d30a28, l: 0xe28fecf9da5df90f };
/// `1/ln 2`, units `2^-191`.
const LOG2E_W3: W3 = W3 { h: 0xb8aa3b295c17f0bbbe87fed0691d3e88, l: 0xeb577aa8dd695a59 };
/// `1/ln 10`, units `2^-193`.
const LOG10E_W3: W3 = W3 { h: 0xde5bd8a937287195355baaafad33dc32, l: 0x3ee3460245c9a202 };

pub(super) const ZERO: W3 = W3 { h: 0, l: 0 };

/// An unrounded 192-bit value `±m·2^e`, `m` in `[2^191, 2^192)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct QVal {
    pub(super) neg: bool,
    pub(super) m: W3,
    pub(super) e: i32,
}

impl QVal {
    /// Exact 1.
    pub(super) const ONE: QVal = QVal { neg: false, m: ONE, e: -191 };
    /// Exact 2.
    pub(super) const TWO: QVal = QVal { neg: false, m: ONE, e: -190 };

    /// Exact `QVal` of a finite nonzero binary128 operand (`m` in `[2^112, 2^113)`).
    #[inline(always)]
    pub(super) fn from_norm(neg: bool, m: u128, e: i32) -> QVal {
        QVal { neg, m: W3 { h: m << 15, l: 0 }, e: e - 79 }
    }

    /// Scale by `2^k` (exact).
    #[inline(always)]
    pub(super) fn ldexp(self, k: i32) -> QVal {
        QVal { e: self.e + k, ..self }
    }

    /// Replace the sign.
    #[inline(always)]
    pub(super) fn signed(self, neg: bool) -> QVal {
        QVal { neg, ..self }
    }
}

/// Normalise a finite nonzero binary128 `Num` to `(m, e)` with `m` in `[2^112, 2^113)`.
#[inline(always)]
pub(super) fn unpack_f128(n: &Num) -> Option<(u128, i32)> {
    if n.kind != Kind::Finite || n.sig == 0 || n.sig >> 113 != 0 {
        return None;
    }
    let lz = n.sig.leading_zeros() - 15;
    Some((n.sig << lz, n.exp - lz as i32))
}

/// `a · b` within `2^-187.4` relative.
#[inline(always)]
pub(super) fn mul_q(a: QVal, b: QVal) -> QVal {
    let p = mulhi3(a.m, b.m);
    let l = p.h.leading_zeros();
    QVal { neg: a.neg ^ b.neg, m: p.shl(l), e: a.e + b.e + 192 - l as i32 }
}

/// `|a| + |b|` with `a`'s sign, within `2^-189` relative.
#[inline(always)]
pub(super) fn add_pos_q(a: QVal, b: QVal) -> QVal {
    let (hi, lo) = if a.e >= b.e { (a, b) } else { (b, a) };
    let d = (hi.e - lo.e) as u32;
    let s = hi.m.shr(1).add(lo.m.shr(d.saturating_add(1)));
    let l = s.h.leading_zeros();
    QVal { neg: a.neg, m: s.shl(l), e: hi.e + 1 - l as i32 }
}

/// `a / b` within `2^-162.2` relative.
#[inline(always)]
pub(super) fn div_q(a: QVal, b: QVal) -> QVal {
    let q = div3(a.m, b.m);
    let l = q.h.leading_zeros();
    QVal { neg: a.neg ^ b.neg, m: q.shl(l), e: a.e - b.e - 190 - l as i32 }
}

/// `√|a|` within `2^-186` relative, seeded by `hw`.
#[inline(always)]
pub(super) fn sqrt_q(a: QVal, hw: impl Fn(f64) -> f64) -> QVal {
    let (wh, wl, exp) = if a.e & 1 == 0 {
        let wh = a.m.h >> 2;
        let wl = ((a.m.h & 3) << 126) | (u128::from(a.m.l) << 62);
        (wh, wl, a.e / 2 - 95)
    } else {
        let wh = a.m.h >> 3;
        let wl = ((a.m.h & 7) << 125) | (u128::from(a.m.l) << 61);
        (wh, wl, (a.e - 189) / 2)
    };
    let (s, _) = root3((wh, wl), hw);
    let l = s.h.leading_zeros();
    QVal { neg: false, m: s.shl(l), e: exp - l as i32 }
}

/// `f(x)` rounded into `F` (binary128) in `mode` when the tier decides it; `None` sends the
/// caller to the 384-bit route. `n` is finite, nonzero, inside the function's domain and outside
/// the exact and tiny cases the caller settles.
pub(crate) fn eval<F: Float>(k: Kernel, n: &Num, mode: Rounding) -> Option<(F, Status)> {
    if F::PREC != 113 || F::EXPLICIT {
        return None;
    }
    let (m, e) = unpack_f128(n)?;
    match k {
        Kernel::Exp => {
            let r = exp_q_wide(QVal::from_norm(n.neg, m, e))?;
            round_exp_signed::<F>(false, r.m, r.e, mode, ERR)
        }
        Kernel::Exp2 => {
            let (rm, re) = exp2_kernel(n.neg, m, e)?;
            round_exp_signed::<F>(false, rm, re, mode, ERR)
        }
        Kernel::Exp10 => {
            let (rm, re) = exp10_kernel(n.neg, m, e)?;
            round_exp_signed::<F>(false, rm, re, mode, ERR)
        }
        Kernel::Expm1 => {
            let r = expm1_q_wide(QVal::from_norm(n.neg, m, e))?;
            round_exp_signed::<F>(r.neg, r.m, r.e, mode, ERR_EXPM1)
        }
        Kernel::Log if !n.neg => {
            let r = ln_w3(W3 { h: m << 15, l: 0 }, e - 79)?;
            round_within::<F>(r.neg, r.m, r.e, mode, ERR)
        }
        Kernel::Log2 if !n.neg => {
            let r = mul_q(ln_w3(W3 { h: m << 15, l: 0 }, e - 79)?, QVal { neg: false, m: LOG2E_W3, e: -191 });
            round_within::<F>(r.neg, r.m, r.e, mode, ERR)
        }
        Kernel::Log10 if !n.neg => {
            let r = mul_q(ln_w3(W3 { h: m << 15, l: 0 }, e - 79)?, QVal { neg: false, m: LOG10E_W3, e: -193 });
            round_within::<F>(r.neg, r.m, r.e, mode, ERR)
        }
        Kernel::Log1p => {
            let r = log1p_kernel(n.neg, m, e)?;
            round_within::<F>(r.neg, r.m, r.e, mode, ERR)
        }
        _ => None,
    }
}

/// `a − b` modulo `2^192`.
pub(super) fn wsub(a: W3, b: W3) -> W3 {
    let (l, borrow) = a.l.overflowing_sub(b.l);
    W3 { h: a.h.wrapping_sub(b.h).wrapping_sub(u128::from(borrow)), l }
}

/// `a + b` modulo `2^192`.
pub(super) fn wadd(a: W3, b: W3) -> W3 {
    let (l, carry) = a.l.overflowing_add(b.l);
    W3 { h: a.h.wrapping_add(b.h).wrapping_add(u128::from(carry)), l }
}

/// `h·2^64 + lo` modulo `2^192` (two's complement) for a signed table word and its third limb.
fn signed3(h: i128, lo: i64) -> W3 {
    W3 { h: (h as u128).wrapping_sub(u128::from(lo < 0)), l: lo as u64 }
}

/// `⌊v/2^n⌋` of a signed (two's complement) `v`, `0 < n < 64`.
fn sar(v: W3, n: u32) -> W3 {
    W3 { h: ((v.h as i128) >> n) as u128, l: (v.l >> n) | ((v.h as u64) << (64 - n)) }
}

/// A nonzero `v` shifted left until bit 191 is set, and the shift.
pub(super) fn normalize(v: W3) -> (W3, u32) {
    let up = |v: W3| W3 { h: (v.h << 64) | u128::from(v.l), l: 0 };
    let (v, base) = if v.h >> 64 != 0 { (v, 0) } else { (up(v), 64) };
    let (v, base) = if v.h >> 64 != 0 { (v, base) } else { (up(v), base + 64) };
    let n = v.h.leading_zeros();
    (v.shl(n), base + n)
}

/// `h_3 = 1/3! ± a·h_4` in units `2^-130` for `|r| = a·2^-199 < 2^-8.5` (`rneg`: `r < 0`).
#[inline(always)]
fn exp_poly_h3(a: W3, rneg: bool) -> u128 {
    let a1 = (a.h >> 63) as u64; // units 2^-72
    let ah = (a.h << 1) | u128::from(a.l >> 63); // units 2^-136
    let s64 = |c: u64, v: u64| if rneg { c - v } else { c + v };
    let s128 = |c: u128, v: u128| if rneg { c - v } else { c + v };
    let h = s64(WQ_E12, mulhi64(a1, WQ_E13) >> 12);
    let h = s64(WQ_E11, mulhi64(a1, h) >> 11);
    let h = s64(WI_E10, mulhi64(a1, h) >> 12);
    let h = s64(WI_E9, mulhi64(a1, h) >> 11);
    let h = s128(WQ_E8, mul_wide(ah, h) >> 11);
    let h = s128(WQ_E7, mulhi(ah, h) >> 11);
    let h = s128(WQ_E6, mulhi(ah, h) >> 11);
    let h = s128(WQ_E5, mulhi(ah, h) >> 11);
    let h = s128(WI_E4, mulhi(ah, h) >> 10);
    s128(WI_E3, mulhi(ah, h) >> 10)
}

/// `2^(ks/128) · e^(±a·2^-199)` as `(M, E)`, `M` in `[2^191, 2^192)`, within `2^-150` relative.
#[inline(always)]
fn exp_from_reduced(ks: i64, rneg: bool, a: W3) -> (W3, i32) {
    let h3 = exp_poly_h3(a, rneg);
    let a2_206 = mulhi3(a, a); // a^2, units 2^-206
    let ah = (a.h << 1) | u128::from(a.l >> 63); // units 2^-136
    let a3h3 = mulhi(mulhi(a2_206.h, ah), h3); // a^3·h3, units 2^-152
    let a3h3_199 = W3 { h: a3h3 >> 17, l: (a3h3 << 47) as u64 };
    let half_a2 = a2_206.shr(8); // a^2/2, units 2^-199
    let q = if rneg { half_a2.sub(a3h3_199) } else { half_a2.add(a3h3_199) };
    let p = if rneg { a.sub(q) } else { a.add(q) }; // |e^r − 1|, units 2^-199
    let j = (ks & 127) as usize;
    let tj = W3::with_lo(WI_EXP2T[j], WQ_EXP2T_LO[j]); // units 2^-191
    let d = mulhi3(tj, p).shr(7);
    let rv = if rneg { tj.sub(d) } else { tj.add(d) };
    let kk = (ks >> 7) as i32;
    if rv.h >> 127 == 0 { (rv.shl(1), kk - 192) } else { (rv, kk - 191) }
}

/// Reduce `z` (`|z| < 2^14`) modulo `ln(2)/128`: `(k, ks, rneg, a)` with `|r| = a·2^-199`.
#[inline(always)]
fn reduce_exp_q(z: QVal) -> Option<(u64, i64, bool, W3)> {
    if z.e + 191 >= 14 {
        return None;
    }
    let p = (z.m.h >> 64) * (WI_C_E >> 64);
    let sh = -z.e - 72; // >= 106
    let k = if sh >= 129 { 0 } else { (((p >> (sh - 1)) + 1) >> 1) as u64 };
    let t = z.e + 199;
    let x = if t >= 0 { z.m.shl_any(t as u32) } else { z.m.shr((-t) as u32) };
    let lq = W3::with_lo(WI_L, WQ_L_LO);
    let lo = u128::from(k) * u128::from(lq.l);
    let r = wsub(x, W3 { h: u128::from(k).wrapping_mul(lq.h).wrapping_add(lo >> 64), l: lo as u64 });
    let r_neg = r.h >> 127 != 0;
    let a = if r_neg { wsub(ZERO, r) } else { r };
    let ks = if z.neg { -(k as i64) } else { k as i64 };
    Some((k, ks, r_neg != z.neg, a))
}

/// `e^z` for any 192-bit `QVal` with `|z| < 2^14`, within `2^-150` relative of `e^z`.
pub(super) fn exp_q_wide(z: QVal) -> Option<QVal> {
    let (_, ks, rneg, a) = reduce_exp_q(z)?;
    let (m, e) = exp_from_reduced(ks, rneg, a);
    Some(QVal { neg: false, m, e })
}

/// `e^z − 1` for any 192-bit `QVal` with `|z| < 2^14`: direct series for `k = 0` (`< 2^-145`),
/// `e^z − 1` for `k != 0` (`< 2^-141.4` relative).
pub(super) fn expm1_q_wide(z: QVal) -> Option<QVal> {
    let (k, ks, rneg, a) = reduce_exp_q(z)?;
    if k == 0 {
        let h3 = exp_poly_h3(a, z.neg);
        let z_half = z.m.shr((-z.e - 190) as u32); // |z|/2, units 2^-191
        let z2_h = mulhi3(z.m, z.m).h;
        let t_128 = mulhi(z2_h, h3);
        let z2h3 = W3 { h: t_128, l: 0 }.shr((-(2 * z.e + 381)) as u32);
        let h1 = if z.neg { ONE.sub(z_half).add(z2h3) } else { ONE.add(z_half).add(z2h3) };
        let (pn, l) = normalize(mulhi3(z.m, h1));
        return Some(QVal { neg: z.neg, m: pn, e: z.e + 1 - l as i32 });
    }
    let (em, ee) = exp_from_reduced(ks, rneg, a);
    let big = ee + 191;
    if big >= 192 {
        return Some(QVal { neg: false, m: em, e: ee });
    }
    if big >= 0 {
        let (dn, l) = normalize(em.sub(ONE.shr(big as u32)));
        Some(QVal { neg: false, m: dn, e: ee - l as i32 })
    } else {
        let (dn, l) = normalize(ONE.sub(em.shr((-big) as u32)));
        Some(QVal { neg: true, m: dn, e: -191 - l as i32 })
    }
}

/// `2^x` for `|x| = m·2^e < 2^15`, `m` in `[2^112, 2^113)`, within `2^-150` relative.
fn exp2_kernel(neg: bool, m: u128, e: i32) -> Option<(W3, i32)> {
    if e + 112 >= 15 {
        return None;
    }
    let lq = W3::with_lo(WI_L, WQ_L_LO);
    let sh = -(e + 7); // >= 91
    let (k, up, a) = if sh > 128 {
        (0u64, false, mul32(lq, m).shr((-(e + 135)) as u32))
    } else {
        let int_part = if sh < 113 { (m >> sh) as u64 } else { 0 };
        let frac = m << (128 - sh);
        let up = frac >> 127 != 0;
        let f_abs = if up { frac.wrapping_neg() } else { frac };
        (int_part + u64::from(up), up, mul32(lq, f_abs))
    };
    let ks = if neg { -(k as i64) } else { k as i64 };
    Some(exp_from_reduced(ks, up != neg, a))
}

/// Exact `m · c` (113-bit × 192-bit -> 305-bit) shifted right by `s` modulo `2^192`.
fn mul_u128_w3_shr(m: u128, c: W3, s: u32) -> W3 {
    if s >= 320 {
        return ZERO;
    }
    let (m0, m1) = (m & M64, m >> 64);
    let (c0, c1, c2) = (u128::from(c.l), c.h & M64, c.h >> 64);
    let (m0c1, m1c0, m0c2, m1c1, m1c2) = (m0 * c1, m1 * c0, m0 * c2, m1 * c1, m1 * c2);
    let p0 = m0 * c0;
    let p1 = (p0 >> 64) + (m0c1 & M64) + (m1c0 & M64);
    let p2 = (p1 >> 64) + (m0c1 >> 64) + (m1c0 >> 64) + (m0c2 & M64) + (m1c1 & M64);
    let p3 = (p2 >> 64) + (m0c2 >> 64) + (m1c1 >> 64) + (m1c2 & M64);
    let p4 = (p3 >> 64) + (m1c2 >> 64);
    let prod = [p0 as u64, p1 as u64, p2 as u64, p3 as u64, p4 as u64];
    let (ws, bs) = ((s / 64) as usize, s % 64);
    let w = |i: usize| if i < 5 { prod[i] } else { 0 };
    let word = |k: usize| {
        let a = w(ws + k);
        if bs == 0 { a } else { (a >> bs) | (w(ws + k + 1) << (64 - bs)) }
    };
    W3 { h: (u128::from(word(2)) << 64) | u128::from(word(1)), l: word(0) }
}

/// `10^x` for `|x| = m·2^e < 2^13`, `m` in `[2^112, 2^113)`, within `2^-150` relative.
fn exp10_kernel(neg: bool, m: u128, e: i32) -> Option<(W3, i32)> {
    if e + 112 >= 13 {
        return None;
    }
    let p = (m >> 49) * (WI_C_10 >> 64);
    let sh = 6 - e; // >= 106
    let k = if sh >= 129 { 0 } else { (((p >> (sh - 1)) + 1) >> 1) as u64 };
    let x = mul_u128_w3_shr(m, LN10_W3, (-(e + 9)) as u32);
    let lq = W3::with_lo(WI_L, WQ_L_LO);
    let lo = u128::from(k) * u128::from(lq.l);
    let r = wsub(x, W3 { h: u128::from(k).wrapping_mul(lq.h).wrapping_add(lo >> 64), l: lo as u64 });
    let r_neg = r.h >> 127 != 0;
    let a = if r_neg { wsub(ZERO, r) } else { r };
    let ks = if neg { -(k as i64) } else { k as i64 };
    Some(exp_from_reduced(ks, r_neg != neg, a))
}

/// `±M·2^E` (`M` in `[2^191, 2^192)`) rounded into `F` in `mode` for normal, subnormal and
/// overflowing results, using error margin `err` (`< 2^76`) in units of `M`'s last place.
pub(super) fn round_exp_signed<F: Float>(neg: bool, m: W3, e: i32, mode: Rounding, err: u128) -> Option<(F, Status)> {
    let be = e + 191 + F::EMAX;
    if (1..2 * F::EMAX).contains(&be) {
        return round_within::<F>(neg, m, e, mode, err);
    }
    if be > 2 * F::EMAX {
        if be == 2 * F::EMAX + 1 && (m.h, m.l) <= ((1u128 << 127) + (err >> 64), err as u64) {
            return None;
        }
        return Some(crate::elem::overflow(neg, mode));
    }
    let s = if be <= 0 { 80 - be } else { 79 };
    if s > 192 {
        if be == -113 && m.h >= u128::MAX - (err >> 64) - 2 {
            return None;
        }
        let (v, flags) = float::round::<F>(Exact { neg, sig: 0, exp: 0, sticky: true }, mode);
        return Some((v, float::range_errno(v, Status::flags(flags))));
    }
    if be == 0 && m.h >> 15 == (1 << 113) - 1 {
        return None;
    }
    let m2 = m.shr((s - 79) as u32);
    let low = ((m2.h & 0x7fff) << 64) | u128::from(m2.l);
    let e2 = err + 1;
    if (low & ((1 << 78) - 1)).wrapping_sub(e2) > (1 << 78) - 2 * e2 {
        return None;
    }
    let (v, flags) = float::round::<F>(Exact { neg, sig: m2.h >> 14, exp: e + s - 1, sticky: true }, mode);
    Some((v, float::range_errno(v, Status::flags(flags))))
}

/// `h_1 = ln(1 ± w) / (±w)` in units `2^-191` for `w = |u|·2^192 < 2^179.02`.
#[inline(always)]
fn ln_poly_h1(w: W3, upos: bool) -> W3 {
    let w1 = (w.h >> 52) as u64; // units 2^-76
    let wh = (w.h << 12) | u128::from(w.l >> 52); // units 2^-140
    let s64 = |c: u64, v: u64| if upos { c - v } else { c + v };
    let s128 = |c: u128, v: u128| if upos { c - v } else { c + v };
    let h = s64(WQ_G10, mulhi64(w1, WQ_G11) >> 12);
    let h = s64(WQ_G9, mulhi64(w1, h) >> 12);
    let h = s64(1 << 63, mulhi64(w1, h) >> 13);
    let h = s128(WQ_G7, mul_wide(wh, h) >> 12);
    let h = s128(WQ_G6, mulhi(wh, h) >> 12);
    let h = s128(WQ_G5, mulhi(wh, h) >> 12);
    let h = s128(1 << 127, mulhi(wh, h) >> 13);
    let h3 = s128(WI_G3, mulhi(wh, h) >> 12);
    let t = mulhi(mulhi(wh, wh), h3); // w^2·h3, units 2^-153
    let half = w.shr(2); // w/2, units 2^-191
    if upos { ONE.sub(half) } else { ONE.add(half) }.add(W3 { h: t >> 26, l: (t << 38) as u64 })
}

/// `ln(m·2^e)` for any 192-bit `m` in `[2^191, 2^192)`, within `2^-145.9` relative (`None` at 1).
pub(super) fn ln_w3(m: W3, e: i32) -> Option<QVal> {
    let i = ((m.h >> 120) & 127) as usize;
    let ee = e + 191 + i32::from(i >= 64);
    let c1 = u128::from(WI_C1[i]);
    let p0 = u128::from(m.l) * c1;
    let p1 = (m.h & M64) * c1 + (p0 >> 64);
    let p2 = (m.h >> 64) * c1 + (p1 >> 64);
    let u1 = W3 { h: (p2 << 48) | ((p1 & M64) >> 16), l: ((p1 << 48) | ((p0 & M64) >> 16)) as u64 };
    let i2 = (((u1.h as i128) + (1 << 115)) >> 116) as i32;
    let c2 = WI_C2[(i2 + 32) as usize];
    let u1_neg = u1.h >> 127 != 0;
    let ua = if u1_neg { wsub(ZERO, u1) } else { u1 };
    let c2u = u128::from(c2);
    let q0 = u128::from(ua.l) * c2u;
    let q1 = (ua.h & M64) * c2u + (q0 >> 64);
    let q2 = (ua.h >> 64) * c2u + (q1 >> 64);
    let prod = W3 { h: (q2 << 1) | ((q1 & M64) >> 63), l: ((q1 << 1) | ((q0 & M64) >> 63)) as u64 };
    let prod = if u1_neg { wsub(ZERO, prod) } else { prod };
    let u2 = W3 { h: prod.h.wrapping_add(((i128::from(c2) - (1 << 63)) << 65) as u128), l: prod.l };
    let upos = u2.h >> 127 == 0;
    let w = if upos { u2 } else { wsub(ZERO, u2) };
    let h1 = ln_poly_h1(w, upos);
    let (p, lzw) = if w == ZERO {
        (ZERO, 0)
    } else {
        let (wn, lzw) = normalize(w);
        (mulhi3(wn, h1), lzw)
    };
    if ee == 0 && WI_L1[i] == 0 && i2 == 0 {
        if p == ZERO {
            return None;
        }
        let (pn, l) = normalize(p);
        return Some(QVal { neg: !upos, m: pn, e: -191 - (lzw + l) as i32 });
    }
    ln_combine(ee, i, i2, upos, p, lzw)
}

/// Final sum `ee·ln 2 − ln c1 − ln c2 ± P` of [`ln_w3`].
#[inline(always)]
fn ln_combine(ee: i32, i: usize, i2: i32, upos: bool, p: W3, lzw: u32) -> Option<QVal> {
    let l1 = signed3(WI_L1[i], WQ_L1_LO[i]); // units 2^-191
    let l2 = signed3(WI_L2[(i2 + 32) as usize], WQ_L2_LO[(i2 + 32) as usize]); // units 2^-197
    let (s, units) = if ee == 0 {
        let pt = p.shr(lzw);
        (wadd(wadd(l1, sar(l2, 6)), if upos { pt } else { wsub(ZERO, pt) }), 191)
    } else {
        let ln2 = W3::with_lo(WI_LN2_113, WQ_LN2_LO);
        let ea = u64::from(ee.unsigned_abs());
        let lo = u128::from(ea) * u128::from(ln2.l);
        let el = W3 { h: u128::from(ea) * ln2.h + (lo >> 64), l: lo as u64 };
        let pt = p.shr(lzw + 14);
        let s = wadd(wadd(if ee < 0 { wsub(ZERO, el) } else { el }, sar(l1, 14)), sar(l2, 20));
        (if upos { wadd(s, pt) } else { wsub(s, pt) }, 177)
    };
    if s == ZERO {
        return None;
    }
    let neg = s.h >> 127 != 0;
    let (sn, l) = normalize(if neg { wsub(ZERO, s) } else { s });
    Some(QVal { neg, m: sn, e: -(units + l as i32) })
}

/// `ln(1 + v)` for a positive 192-bit `QVal`, within `2^-145.8` relative.
pub(super) fn ln1p_q(v: QVal) -> Option<QVal> {
    if v.e + 191 <= -14 {
        let w = v.m.shr((-v.e - 192) as u32);
        let h1 = ln_poly_h1(w, !v.neg);
        let (pn, l) = normalize(mulhi3(v.m, h1));
        return Some(QVal { neg: v.neg, m: pn, e: v.e + 1 - l as i32 });
    }
    let u = add_pos_q(QVal::ONE, v);
    ln_w3(u.m, u.e)
}

/// `ln(1 + x)` for `x = ±m·2^e > −1`, `m` in `[2^112, 2^113)`, within `2^-145.8` relative.
fn log1p_kernel(neg: bool, m: u128, e: i32) -> Option<QVal> {
    if e + 112 <= -14 {
        return ln1p_q(QVal::from_norm(neg, m, e));
    }
    if !neg {
        let u = add_pos_q(QVal::ONE, QVal::from_norm(false, m, e));
        return ln_w3(u.m, u.e);
    }
    // -1 < x <= -2^-13: -125 <= e <= -113, so 1 - |x| is exact in u128.
    let sh = u32::try_from(-e).ok().filter(|&k| k <= 127)?;
    let diff = (1u128 << sh).checked_sub(m).filter(|&d| d != 0)?;
    let lz = diff.leading_zeros();
    ln_w3(W3 { h: diff << lz, l: 0 }, e - 64 - lz as i32)
}

#[cfg(test)]
mod tests {
    // Spec clause: §10.3 (_Float128 exp/exp2/exp10/expm1/log/log2/log10/log1p correctly rounded, D-10.19).
    use super::super::super::tests::{MODES, Rng, Tally};
    use super::super::tests::{fixed3, value};
    use super::*;
    use crate::float::F128;
    use crate::mp::{self, Mp};

    fn x3(v: W3) -> (u128, u64) {
        (v.h, v.l)
    }

    #[test]
    fn constants_are_the_rounded_values() {
        let one = Mp::from_i64(1);
        let mut f = vec![one]; // f[k] = 1/k!
        for k in 1..=13u64 {
            let next = f[f.len() - 1].div_u64(k);
            f.push(next);
        }
        let x1 = |v: u64| (0, v);
        let x2 = |v: u128| (v >> 64, v as u64);
        let (ln2, ln10) = (mp::ln2(), mp::ln10());
        let pinned: [((u128, u64), Mp, i64); 16] = [
            (x1(WQ_E13), f[13], 96),
            (x1(WQ_E12), f[12], 92),
            (x1(WQ_E11), f[11], 89),
            (x2(WQ_E8), f[8], 143),
            (x2(WQ_E7), f[7], 140),
            (x2(WQ_E6), f[6], 137),
            (x2(WQ_E5), f[5], 134),
            (x1(WQ_G11), one.div_u64(11), 67),
            (x1(WQ_G10), one.div_u64(10), 67),
            (x1(WQ_G9), one.div_u64(9), 67),
            (x2(WQ_G7), one.div_u64(7), 130),
            (x2(WQ_G6), one.div_u64(6), 130),
            (x2(WQ_G5), one.div_u64(5), 130),
            (x3(LN10_W3), ln10, 190),
            (x3(LOG2E_W3), one.div(ln2), 191),
            (x3(LOG10E_W3), one.div(ln10), 193),
        ];
        for (c, v, units) in pinned {
            assert_eq!(c, fixed3(v, units), "units {units}");
        }
        assert_eq!(x3(W3::with_lo(WI_L, WQ_L_LO)), fixed3(ln2.ldexp(-7), 199), "ln2/128");
        assert_eq!(x3(W3::with_lo(WI_LN2_113, WQ_LN2_LO)), fixed3(ln2, 177), "ln 2");
        for j in 0..128 {
            let t = mp::exp(ln2.mul(Mp::from_i64(j as i64)).ldexp(-7));
            assert_eq!(x3(W3::with_lo(WI_EXP2T[j], WQ_EXP2T_LO[j])), fixed3(t, 191), "2^({j}/128)");
        }
        let check = |v: W3, c: Mp, unit: bool, above: bool, units: i64, what: &str| {
            if unit {
                assert_eq!(x3(v), (0, 0), "{what}");
                return;
            }
            assert_eq!(v.h >> 127 != 0, above, "{what}: sign");
            let a = if above { wsub(ZERO, v) } else { v };
            assert_eq!(x3(a), fixed3(mp::ln_atanh(c), units), "{what}");
        };
        for i in 0..128 {
            let one_c = if i >= 64 { 1u32 << 16 } else { 1 << 17 };
            let c = Mp::from_u128(false, u128::from(WI_C1[i]), if i >= 64 { -16 } else { -17 });
            check(signed3(WI_L1[i], WQ_L1_LO[i]), c, WI_C1[i] == one_c, WI_C1[i] > one_c, 191, &format!("L1[{i}]"));
        }
        for ii in 0..65 {
            let c = Mp::from_u128(false, u128::from(WI_C2[ii]), -63);
            let l = signed3(WI_L2[ii], WQ_L2_LO[ii]);
            check(l, c, WI_C2[ii] == 1 << 63, WI_C2[ii] > 1 << 63, 197, &format!("L2[{ii}]"));
        }
    }

    #[test]
    fn exp_rounding_matches_the_exact_value_in_every_range() {
        let mut g = Rng(0x5851_f42d_4c95_7f2d);
        let emax = F128::EMAX;
        let mut decided = 0;
        for be in [-130, -113, -112, -60, -1, 0, 1, 2, 2 * emax - 1, 2 * emax, 2 * emax + 1] {
            let e = be - 191 - emax;
            for t in 0..24 {
                let mut m = W3 { h: (u128::from(g.next()) << 64) | u128::from(g.next()) | 1 << 127, l: g.next() };
                if t % 3 == 0 {
                    m.h |= (1 << 127) - 1;
                }
                for neg in [false, true] {
                    for mode in MODES {
                        if let Some(got) = round_exp_signed::<F128>(neg, m, e, mode, ERR) {
                            decided += 1;
                            assert_eq!(got, mp::round::<F128>(value(neg, m, e), mode), "be {be} {neg} {mode:?}");
                        }
                    }
                }
            }
            let up = if be <= 0 { (1 - be) as u32 } else { 0 };
            if up < 64 && be <= 2 * emax {
                let lim = if (1..2 * emax).contains(&be) { ERR } else { ERR + 1 };
                for (low, ok) in [(lim, true), (lim - 1, false), ((1 << 78) - lim, true), ((1 << 78) - lim + 1, false)] {
                    let m = W3 { h: (1 << (127 - up)) | (low >> 64), l: low as u64 }.shl(up);
                    assert_eq!(
                        round_exp_signed::<F128>(false, m, e, Rounding::Nearest, ERR).is_some(),
                        ok,
                        "be {be} low {low:#x}"
                    );
                }
            }
        }
        // At be == 2*emax + 1, values within `err` above 2^191 must be refused (true value may
        // lie strictly below 2^16384 where directed rounding toward zero does not overflow),
        // while values strictly above `2^191 + err` overflow in all four modes.
        let e_ov = 2 * emax + 1 - 191 - emax;
        for err in [ERR, (1u128 << 62) + (1 << 44) + 16] {
            let at_lim = W3 { h: (1u128 << 127) + (err >> 64), l: err as u64 };
            let above_lim = at_lim.add(W3 { h: 0, l: 1 });
            for neg in [false, true] {
                for mode in MODES {
                    assert!(
                        round_exp_signed::<F128>(neg, ONE, e_ov, mode, err).is_none(),
                        "be 2*emax+1 at 2^191 must refuse ({neg} {mode:?})"
                    );
                    assert!(
                        round_exp_signed::<F128>(neg, at_lim, e_ov, mode, err).is_none(),
                        "be 2*emax+1 at 2^191+err must refuse ({neg} {mode:?})"
                    );
                    assert_eq!(
                        round_exp_signed::<F128>(neg, above_lim, e_ov, mode, err),
                        Some(crate::elem::overflow(neg, mode)),
                        "be 2*emax+1 above 2^191+err must overflow ({neg} {mode:?})"
                    );
                }
            }
        }
        assert!(decided > 1000, "{decided} decided");
    }

    fn oracle(k: Kernel, n: &Num) -> Mp {
        let v = Mp::from_u128(n.neg, n.sig, i64::from(n.exp));
        match k {
            Kernel::Exp => mp::exp(v),
            Kernel::Exp2 => mp::exp(v.mul(mp::ln2())),
            Kernel::Exp10 => mp::exp(v.mul(mp::ln10())),
            Kernel::Expm1 => mp::exp(v).sub(Mp::from_i64(1)),
            Kernel::Log => mp::ln_atanh(v),
            Kernel::Log2 => mp::ln_atanh(v).div(mp::ln2()),
            Kernel::Log10 => mp::ln_atanh(v).div(mp::ln10()),
            Kernel::Log1p => mp::ln1p(v),
        }
    }

    fn kernel_val(k: Kernel, n: &Num) -> Option<QVal> {
        let (m, e) = unpack_f128(n)?;
        match k {
            Kernel::Exp => exp_q_wide(QVal::from_norm(n.neg, m, e)),
            Kernel::Exp2 => exp2_kernel(n.neg, m, e).map(|(m, e)| QVal { neg: false, m, e }),
            Kernel::Exp10 => exp10_kernel(n.neg, m, e).map(|(m, e)| QVal { neg: false, m, e }),
            Kernel::Expm1 => expm1_q_wide(QVal::from_norm(n.neg, m, e)),
            Kernel::Log => ln_w3(W3 { h: m << 15, l: 0 }, e - 79),
            Kernel::Log2 => ln_w3(W3 { h: m << 15, l: 0 }, e - 79)
                .map(|r| mul_q(r, QVal { neg: false, m: LOG2E_W3, e: -191 })),
            Kernel::Log10 => ln_w3(W3 { h: m << 15, l: 0 }, e - 79)
                .map(|r| mul_q(r, QVal { neg: false, m: LOG10E_W3, e: -193 })),
            Kernel::Log1p => log1p_kernel(n.neg, m, e),
        }
    }

    fn operand(g: &mut Rng, b: usize) -> (Kernel, Num) {
        let r128 = |g: &mut Rng| (u128::from(g.next()) << 64) | u128::from(g.next());
        let sig = (r128(g) >> 15) | 1 << 112;
        let fin = |neg: bool, sig: u128, exp: i32| Num { neg, kind: Kind::Finite, sig, exp };
        let mut range = |lo: u128, hi: u128| lo + r128(g) % (hi - lo);
        match b {
            3 => (Kernel::Exp, fin(false, range(11355 << 99, 11357 << 99), -99)),
            4 => (Kernel::Exp, fin(true, range(11355 << 99, 11433 << 99), -99)),
            5 => (Kernel::Exp, fin(true, range((114327 << 99) / 10, (114335 << 99) / 10), -99)),
            9 => (Kernel::Log, fin(false, (r128(g) >> 16) | 1, -16494)),
            10 | 11 => {
                let d = (r128(g) >> (16 + g.next() % 100)) | 1;
                (Kernel::Log, if b == 10 { fin(false, (1 << 112) + d, -112) } else { fin(false, (1 << 113) - d, -113) })
            }
            _ => {
                let (k, (lo, hi)) = match b {
                    0..3 => (Kernel::Exp, [(-116, -9), (-8, 3), (4, 13)][b]),
                    _ => (Kernel::Log, [(-16382, -2), (-1, 0), (1, 16383)][b - 6]),
                };
                let top = lo + (g.next() % (hi - lo + 1) as u64) as i32;
                (k, fin(k == Kernel::Exp && g.next() & 1 != 0, sig, top - 112))
            }
        }
    }

    fn check(k: Kernel, n: &Num, tally: &mut Tally) {
        let want = oracle(k, n);
        let bound_bits = if k == Kernel::Expm1 { B_EXPM1 } else { B };
        match kernel_val(k, n) {
            None => tally.refused += 1,
            Some(r) => {
                let rel = value(r.neg, r.m, r.e).sub(want).div(want).to_f64().abs();
                assert!(rel < (-f64::from(bound_bits)).exp2(), "{k:?} {n:?}: error {rel:e}");
                tally.worst = tally.worst.max(rel);
            }
        }
        for mode in MODES {
            tally.calls += 1;
            match eval::<F128>(k, n, mode) {
                Some(got) => assert_eq!(got, mp::round::<F128>(want, mode), "{k:?} {n:?} {mode:?}"),
                None => tally.undecided += 1,
            }
        }
    }

    fn sweep(g: &mut Rng, per_band: usize, tally: &mut Tally, near: &mut Tally) {
        for b in 0..12 {
            for _ in 0..per_band {
                let (k, n) = operand(g, b);
                check(k, &n, if b >= 10 { &mut *near } else { &mut *tally });
            }
        }
    }

    #[test]
    fn tier_agrees_with_the_wide_route() {
        let (mut tally, mut near) = (Tally::default(), Tally::default());
        sweep(&mut Rng(0x9e37_79b9_7f4a_7c15), 150, &mut tally, &mut near);
        for (k, neg, sig, exp) in [
            (Kernel::Exp, false, 1u128 << 112, -228),
            (Kernel::Exp, true, 1 << 112, -228),
            (Kernel::Log, false, 1, -16494),
            (Kernel::Log, false, (1 << 113) - 1, 16271),
        ] {
            check(k, &Num { neg, kind: Kind::Finite, sig, exp }, &mut tally);
        }
        assert_eq!(tally.refused, 0, "refused inside the tier's range");
        assert!(tally.undecided * 1000 <= tally.calls, "{} of {} undecided", tally.undecided, tally.calls);
        eprintln!(
            "wide_int::quad::explog: {} calls, {} undecided, worst 2^{:.1}; near 1: {} calls, {} undecided, worst 2^{:.1}",
            tally.calls, tally.undecided, tally.worst.log2(), near.calls, near.undecided, near.worst.log2()
        );
    }

    #[test]
    fn all_eight_explog_kernels_agree_with_mp() {
        // Spec clause: §10.3 (_Float128 exp2/exp10/expm1/log2/log10/log1p correctly rounded, D-10.19).
        let mut g = Rng(0x243f_6a88_85a3_08d3);
        let r128 = |g: &mut Rng| (u128::from(g.next()) << 64) | u128::from(g.next());
        let fin = |neg: bool, sig: u128, exp: i32| Num { neg, kind: Kind::Finite, sig, exp };
        let kernels = [
            Kernel::Exp2,
            Kernel::Exp10,
            Kernel::Expm1,
            Kernel::Log2,
            Kernel::Log10,
            Kernel::Log1p,
        ];
        for k in kernels {
            let mut tally = Tally::default();
            let bands: &[(i32, i32, bool)] = match k {
                Kernel::Exp2 => &[(-115, -24, true), (-23, -8, true), (-7, 5, true), (6, 13, true)],
                Kernel::Exp10 => &[(-116, -20, true), (-19, -8, true), (-7, 4, true), (5, 12, true)],
                Kernel::Expm1 => &[(-115, -10, true), (-9, -7, true), (-6, 5, true), (6, 13, false)],
                Kernel::Log2 | Kernel::Log10 => &[(-16382, -2, false), (-1, 0, false), (1, 100, false), (101, 16383, false)],
                Kernel::Log1p => &[(-115, -14, true), (-13, -1, true), (0, 100, false), (101, 16383, false)],
                _ => &[],
            };
            for &(lo, hi, allow_neg) in bands {
                for _ in 0..80 {
                    let top = lo + (g.next() % (hi - lo + 1) as u64) as i32;
                    let sig = ((r128(&mut g) >> 15) | (1 << 112)) | 1; // odd: skips exact powers of 2
                    let neg = allow_neg && (g.next() & 1 != 0);
                    let n = fin(neg, sig, top - 112);
                    if k == Kernel::Expm1 && neg && top >= 6 {
                        continue; // wide::expm1 settles x < -85.1
                    }
                    check(k, &n, &mut tally);
                }
            }
            assert_eq!(tally.refused, 0, "{k:?}: refused inside range");
            assert!(tally.undecided * 100 <= tally.calls, "{k:?}: {} of {} undecided", tally.undecided, tally.calls);
        }
        // Edge cases: log1p near -1, near 0; expm1 around +-ln(2)/256; exp2 subnormal/overflow edges; log2/log10 subnormal.
        let mut edge = Tally::default();
        for d in [1u128, 2, 3, 1 << 40, 1 << 100] {
            check(Kernel::Log1p, &fin(true, (1 << 113) - d, -113), &mut edge);
            check(Kernel::Log2, &fin(false, (1 << 112) + d, -112), &mut edge);
            check(Kernel::Log10, &fin(false, (1 << 113) - d, -113), &mut edge);
        }
        for k in [Kernel::Log2, Kernel::Log10] {
            check(k, &fin(false, 3, -16494), &mut edge);
            check(k, &fin(false, (1 << 113) - 1, 16271), &mut edge);
        }
        // exp2 near subnormal (-16400.5) and overflow (16383.5) and exact 1/128 fractions.
        check(Kernel::Exp2, &fin(true, (16400u128 << 98) + (1 << 97), -98), &mut edge);
        check(Kernel::Exp2, &fin(false, (16383u128 << 99) + (1 << 98), -99), &mut edge);
        check(Kernel::Exp2, &fin(false, 3 << 111, -112), &mut edge);
        check(Kernel::Exp2, &fin(true, 3 << 111, -112), &mut edge);
        // exp10 near subnormal (-4935.5) and overflow (4932.5).
        check(Kernel::Exp10, &fin(true, (4935u128 << 100) + (1 << 99), -100), &mut edge);
        check(Kernel::Exp10, &fin(false, (4932u128 << 100) + (1 << 99), -100), &mut edge);
        // expm1 straddling +-ln(2)/256.
        let ln2_256 = mp::ln2().ldexp(-8);
        let c = crate::float::decode(mp::round::<F128>(ln2_256, Rounding::Nearest).0);
        for neg in [false, true] {
            for d in [-2i128, -1, 0, 1, 2] {
                check(Kernel::Expm1, &fin(neg, c.sig.wrapping_add_signed(d), c.exp), &mut edge);
            }
        }
        assert_eq!(edge.refused, 0, "edge cases refused");
    }

    /// The brief's sweep: 10^7 seeded operands over the twelve bands in the four modes.
    /// `cargo test --release -p niji-math --lib wide_int::quad::explog -- --ignored`.
    #[test]
    #[ignore = "10^7 operands against the 384-bit route: cargo xtask long-sweeps runs it in release (nightly and release runs)"]
    fn tier_agrees_with_the_wide_route_long() {
        const TOTAL: usize = 10_000_000;
        let threads = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
        let tallies: Vec<(Tally, Tally)> = std::thread::scope(|s| {
            let handles: Vec<_> = (0..threads)
                .map(|i| {
                    s.spawn(move || {
                        let mut g = Rng(0x2545_f491_4f6c_dd1d ^ (i as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
                        let (mut tally, mut near) = (Tally::default(), Tally::default());
                        sweep(&mut g, TOTAL / 12 / threads, &mut tally, &mut near);
                        (tally, near)
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p))).collect()
        });
        let (mut all, mut near) = (Tally::default(), Tally::default());
        for (t, n) in &tallies {
            for (a, b) in [(&mut all, t), (&mut near, n)] {
                a.calls += b.calls;
                a.undecided += b.undecided;
                a.refused += b.refused;
                a.worst = a.worst.max(b.worst);
            }
        }
        eprintln!(
            "wide_int::quad::explog long: {} calls, {} undecided, {} refused, worst 2^{:.2}; near 1: {} calls, {} undecided, worst 2^{:.2}",
            all.calls, all.undecided, all.refused, all.worst.log2(), near.calls, near.undecided, near.worst.log2()
        );
        assert!(all.undecided * 100_000 <= all.calls, "{} of {} undecided", all.undecided, all.calls);
    }
}
