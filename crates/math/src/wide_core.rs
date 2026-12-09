//! The long double core interface (spec §10.3; design (d) of the libm design analysis, D-10.137):
//! what a head of the x87 `long double` functions composes. A head filters its special and exact
//! cases, calls the cores and the value arithmetic below on unrounded values [`V`], adds up the
//! relative bounds stated here, and ends in ONE rounding test ([`round`]) valid in every mode; what
//! the test cannot decide goes to the 384-bit route of [`crate::wide`]. Heads never reach into a
//! tier: a later core (the double-double core shared with `double`, migration step M3) replaces the
//! bodies below and keeps these signatures and bounds, or states new bounds the heads re-add.
//!
//! Cores and their relative bounds (each proved where it is implemented):
//! * E: [`exp`] within `2^-110.4` for exact long double arguments and `2^-110.3` for any 128-bit
//!   `x` (the product with `e^l` for its low word `l`, D-10.138), [`expm1`] within `2^-101.8` for
//!   exact arguments (`crate::wide_int_el`, steps E1-E4); `2^-70 <= |x| < 2^14`.
//! * L: [`ln1p`] within `2^-101.2` of `ln(1 + v)` for the `v` it is given, `v > 0`
//!   (`wide_int_el::ln1p_wide`); an error `δ` of `v` itself passes through at most `δ`, since
//!   `v/((1 + v)·ln(1 + v)) <= 1` for `v > 0`. [`ln`] within `2^-103.2` of `ln x` for an exact
//!   operand `x != 1` (`wide_int_el::ln_fix`, the largest of steps L4 (a)-(d)).
//! * Arithmetic on `V`: [`mul`] `2^-126`, [`add`] (magnitudes add) `2^-125`, [`div`] `2^-101.8`
//!   (Newton's correction of a `double` quotient, `crate::wide_int::arc` step 1), [`sqrt`]
//!   `2^-100.3` (the same for the root, step 2; plus half the operand's error). Errors of the
//!   operands add (`mul`, `div`), halve (`sqrt`) or stay at most the larger (`add`: both terms
//!   have the same sign, no cancellation).
//!
//! The rounding test assumes `2^-92` (`crate::wide_int`, constant `B`); every composition in
//! `wide` states its sum, all below `2^-99`. A composition whose bound grows with its operands
//! (`pow`: `y·ln x` carries L's relative error as an absolute one into E) states it in units of
//! the result's last place and calls [`round_within`].

#![allow(clippy::arithmetic_side_effects, clippy::cast_possible_truncation, clippy::cast_possible_wrap, clippy::as_conversions)] // exponents of bounded range, 64-bit words of normalised significands

use crate::float::{Float, Num};
use crate::status::{Rounding, Status};
use crate::wide_int::arc;

/// An unrounded value `±m·2^e`, `m` in `[2^127, 2^128)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct V {
    pub(crate) neg: bool,
    pub(crate) m: u128,
    pub(crate) e: i32,
}

/// 1.
pub(crate) const ONE: V = V { neg: false, m: 1 << 127, e: -127 };
/// 2.
pub(crate) const TWO: V = V { neg: false, m: 1 << 127, e: -126 };

fn norm(neg: bool, m: u128, e: i32) -> V {
    let l = m.leading_zeros(); // m != 0 at every call
    V { neg, m: m << l, e: e - l as i32 }
}

impl V {
    /// `self·2^k` (exact).
    pub(crate) fn ldexp(self, k: i32) -> V {
        V { e: self.e + k, ..self }
    }

    /// `±self`.
    pub(crate) fn signed(self, neg: bool) -> V {
        V { neg, ..self }
    }
}

/// Whether the cores serve format `F`: the x87 format (64-bit significand) only; `_Float128` keeps
/// its own route.
pub(crate) fn serves<F: Float>() -> bool {
    F::PREC == 64 && F::EXPLICIT
}

/// The exact value of a finite nonzero operand.
pub(crate) fn of(n: &Num) -> V {
    norm(n.neg, n.sig, n.exp)
}

/// `|x|` as `s·2^e`, `s` in `[2^63, 2^64)` (the format's 64-bit significand, normalised).
fn word(n: &Num) -> (u128, i32) {
    let lz = n.sig.leading_zeros() as i32 - 64; // sig below 2^64 for this format
    (n.sig << lz, n.exp - lz)
}

/// `x − 1` for a finite `x > 1`: exact while `x < 2^127` (127 bits at most), else within `2^-127`.
pub(crate) fn minus_one(n: &Num) -> V {
    let (s, e) = word(n); // e >= -63 since x > 1
    match e {
        ..=0 => norm(false, s - (1 << -e), e),  // units 2^e, -e <= 63
        1..=63 => norm(false, (s << e) - 1, 0), // an integer below 2^127
        _ => norm(false, s, e),                 // x >= 2^127: the 1 lies below 2^-127 of x
    }
}

/// `1 − |a|` for a finite `|a| < 1`, exact (`None` when `|a| < 2^-64`: the heads never ask).
pub(crate) fn one_minus(n: &Num) -> Option<V> {
    let (s, e) = word(n); // units 2^e, e <= -64 since |a| < 1
    let sh = u32::try_from(-e).ok().filter(|&k| k <= 127)?;
    Some(norm(false, (1u128 << sh) - s, e))
}

/// `self·other`: `2^-126` relative.
pub(crate) fn mul(a: V, b: V) -> V {
    norm(a.neg ^ b.neg, crate::wide_int::mulhi(a.m, b.m), a.e + b.e + 128)
}

/// `|a| + |b|` with `a`'s sign: `2^-125` relative.
pub(crate) fn add(a: V, b: V) -> V {
    let (hi, lo) = if a.e >= b.e { (a, b) } else { (b, a) };
    let d = (hi.e - lo.e) as u32;
    let s = (hi.m >> 1) + lo.m.checked_shr(d + 1).unwrap_or(0);
    norm(a.neg, s, hi.e + 1)
}

/// `a/b`: `2^-101.8` relative.
pub(crate) fn div(a: V, b: V) -> V {
    norm(a.neg ^ b.neg, arc::div(a.m, b.m), a.e - b.e - 126)
}

/// `√|a|`: `2^-100.3` relative (the `double` root `hw` within `2^-52` on `[2^52, 2^54)`), or `None`
/// for the operands within `2^-68` below a power of four the root step does not take.
pub(crate) fn sqrt(a: V, hw: impl Fn(f64) -> f64) -> Option<V> {
    // √(m·2^e): the root step takes w in [2^126, 2^128 − 2^60] and gives √w·2^64.
    let (w, e) = if a.e & 1 == 0 {
        if a.m > u128::MAX - (1 << 60) + 1 {
            return None;
        }
        (a.m, a.e)
    } else {
        (a.m >> 1, a.e + 1) // one bit dropped: 2^-127
    };
    Some(norm(false, arc::sqrt(w, hw).0, e / 2 - 64))
}

/// E: `e^x` (see the module bounds), or `None` outside `2^-70 <= |x| < 2^14`. An `x` of more than
/// 64 bits is `h + l`: `h` its top word (exact, same sign), `l` the rest (`|l| < 2^-63·|x| <
/// 2^-49`, same sign), and `e^x = e^h·(1 + l + l²/2)` (the next term below `2^-149`). In units
/// `2^-127`, `|l|` truncated (1 unit), `l²/2` by `mulhi` (2 units): the factor within `2^-125.4`
/// relative; the product adds `2^-126`: `2^-110.4 + 2^-124.7 < 2^-110.3`.
#[inline]
pub(crate) fn exp(x: V) -> Option<V> {
    if x.m as u64 == 0 { e_core(x, false) } else { exp_wide(x) }
}

/// [`exp`] for an `x` of more than 64 bits, kept out of line: the heads on exact arguments
/// (`coshl`) keep their inlined path.
#[inline(never)]
fn exp_wide(x: V) -> Option<V> {
    let lo = x.m as u64;
    let r = e_core(V { m: x.m ^ u128::from(lo), ..x }, false)?;
    // |l| = lo·2^x.e in units 2^-127: x.e <= -114 (|x| < 2^14), so below 2^77.
    let sh = x.e + 127;
    let t = if sh >= 0 { u128::from(lo) << sh } else { u128::from(lo).checked_shr(sh.unsigned_abs()).unwrap_or(0) };
    let q = crate::wide_int::mulhi(t, t); // l²/2, units 2^-127
    let f = if x.neg { (1u128 << 127) - t + q } else { (1u128 << 127) + t + q };
    Some(mul(r, norm(false, f, -127)))
}

/// E: `e^x − 1` for the exact `x`, as [`exp`].
pub(crate) fn expm1(x: V) -> Option<V> {
    e_core(x, true)
}

fn e_core(x: V, minus_one: bool) -> Option<V> {
    if x.m as u64 != 0 {
        return None; // more than 64 bits: not an exact long double argument
    }
    let (neg, m, e) = crate::wide_int_el::exp_e(x.neg, (x.m >> 64) as u64, x.e + 64, minus_one)?;
    Some(V { neg, m, e })
}

/// L: `ln(1 + v)` for `v > 0` (see the module bounds).
pub(crate) fn ln1p(v: V) -> V {
    let (neg, m, e) = crate::wide_int_el::ln1p_wide(v.m, v.e);
    V { neg, m, e }
}

/// L: `ln x` for a finite positive operand `x != 1` (exact): within `2^-103.2` relative (steps
/// L1-L4 of `crate::wide_int_el`; L4 (a) and (b) near 1 are the largest).
pub(crate) fn ln(n: &Num) -> V {
    let (s, e) = word(n);
    let (neg, m, e) = crate::wide_int_el::ln_fix(s, e);
    V { neg, m, e }
}

/// The one rounding test: `v` (within `2^-92` relative) rounded into `F` in `mode` when that
/// decides it, `None` otherwise (and for results outside the normal range).
pub(crate) fn round<F: Float>(v: V, mode: Rounding) -> Option<(F, Status)> {
    crate::wide_int::round::<F>(v.neg, v.m, v.e, mode)
}

/// [`round`] for a `v` within `err` units of its last place (`v.m`'s lowest bit; `err` below
/// `2^62`): the test of a composition whose bound depends on its operands.
pub(crate) fn round_within<F: Float>(v: V, mode: Rounding, err: u64) -> Option<(F, Status)> {
    crate::wide_int::round_within::<F>(v.neg, v.m, v.e, mode, err)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::cast_sign_loss, clippy::cast_precision_loss)]
mod tests {
    // Spec clause: §10.3 (x87 sinhl, coshl, tanhl, asinhl, acoshl, atanhl correctly rounded in the
    // four directions, D-10.19); D-10.137 (the heads on the cores, each within its stated bound).
    use super::*;
    use crate::float::F80;
    use crate::mp::{self, Mp};
    use crate::wide;

    const MODES: [Rounding; 4] = [Rounding::Nearest, Rounding::Down, Rounding::Up, Rounding::Zero];

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Fun {
        Sinh,
        Cosh,
        Tanh,
        Asinh,
        Acosh,
        Atanh,
    }

    const FUNS: [Fun; 6] = [Fun::Sinh, Fun::Cosh, Fun::Tanh, Fun::Asinh, Fun::Acosh, Fun::Atanh];

    /// Each composition's stated bound (`crate::wide`'s `*_core` comments).
    fn bound(f: Fun) -> f64 {
        let b = match f {
            Fun::Sinh | Fun::Tanh => -100.2,
            Fun::Cosh => -101.7,
            Fun::Asinh => -99.3,
            Fun::Acosh => -99.6,
            Fun::Atanh => -100.5,
        };
        f64::powf(2.0, b)
    }

    #[derive(Default)]
    struct Tally {
        calls: u64,
        undecided: u64,
        refused: u64,
        worst: f64,
        /// pow: calls whose result is subnormal or overflows (the test leaves those to `mp`).
        outside: u64,
    }

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
    }

    /// The x87 value `±sig·2^(top − 63)` (`sig`'s top bit forced).
    fn f80(neg: bool, sig: u64, top: i32) -> F80 {
        let be = (top + 16383) as u128;
        F80((u128::from(neg) << 79) | (be << 64) | u128::from(sig | 1 << 63))
    }

    /// The exact result before rounding, from the 384-bit arithmetic (`crate::wide`'s own route).
    fn want(f: Fun, n: &Num) -> Mp {
        let a = wide::value(n).abs();
        let one = Mp::from_i64(1);
        let r = match f {
            Fun::Sinh => mp::sinh_cosh(a).0,
            Fun::Cosh => return mp::sinh_cosh(a).1,
            Fun::Tanh => {
                let (s, c) = mp::sinh_cosh(a);
                s.div(c)
            }
            Fun::Asinh => {
                let a2 = a.sqr();
                mp::ln1p(a.add(a2.div(one.add(one.add(a2).sqrt()))))
            }
            Fun::Acosh => {
                let t = a.sub(one);
                return mp::ln1p(t.add(t.mul(Mp::from_i64(2).add(t)).sqrt()));
            }
            Fun::Atanh => mp::ln1p(a.ldexp(1).div(one.sub(a))).ldexp(-1),
        };
        if n.neg { r.neg() } else { r }
    }

    /// The composition alone (unrounded), as the head calls it.
    fn approx(f: Fun, n: &Num) -> Option<V> {
        let a = of(n).signed(false);
        let v = match f {
            Fun::Sinh => wide::sinh_core(a),
            Fun::Cosh => return wide::cosh_core(a),
            Fun::Tanh => wide::tanh_core(a),
            Fun::Asinh => wide::asinh_core(a, f64::sqrt),
            Fun::Acosh => return wide::acosh_core(minus_one(n), f64::sqrt),
            Fun::Atanh => one_minus(n).map(|om| wide::atanh_core(a, om)),
        };
        v.map(|v| v.signed(n.neg))
    }

    fn head(f: Fun, x: F80, mode: Rounding) -> (F80, Status) {
        match f {
            Fun::Sinh => wide::sinh(x, mode),
            Fun::Cosh => wide::cosh(x, mode),
            Fun::Tanh => wide::tanh(x, mode),
            Fun::Asinh => wide::asinh_sqrt(x, mode, f64::sqrt),
            Fun::Acosh => wide::acosh_sqrt(x, mode, f64::sqrt),
            Fun::Atanh => wide::atanh(x, mode),
        }
    }

    /// The composition against its bound, then the head in the four modes against the 384-bit
    /// result correctly rounded; `undecided` counts the calls the rounding test sent to `mp`.
    fn check(f: Fun, x: F80, tally: &mut Tally) {
        let n = crate::float::decode(x);
        let w = want(f, &n);
        let v = approx(f, &n);
        match v {
            None => tally.refused += 1,
            Some(v) => {
                let rel = Mp::from_u128(v.neg, v.m, i64::from(v.e)).sub(w).div(w).to_f64().abs(); // results reach 2^16384
                assert!(rel < bound(f), "{f:?} {x:?}: error 2^{:.2} above the stated bound", rel.log2());
                tally.worst = tally.worst.max(rel);
            }
        }
        for mode in MODES {
            tally.calls += 1;
            if v.and_then(|v| round::<F80>(v, mode)).is_none() {
                tally.undecided += 1;
            }
            assert_eq!(head(f, x, mode), mp::round::<F80>(w, mode), "{f:?} {x:?} {mode:?}");
        }
    }

    /// Operand `k` of `f`'s sweep: general draws over the head's core range, every other one in
    /// the function's hard region (near 1 for `acosh` and `atanh`, the ends of the range).
    fn draw(f: Fun, k: usize, g: &mut Rng) -> F80 {
        let neg = f != Fun::Acosh && g.next() & 1 != 0;
        let sig = g.next();
        let pick = |g: &mut Rng, lo: i32, hi: i32| lo + (g.next() % (hi - lo + 1) as u64) as i32;
        let hard = k % 2 == 1;
        match f {
            // [2^-34, 9216): the top binade only up to 1.125·2^13 (overflow beyond 11356.5).
            Fun::Sinh | Fun::Cosh => {
                let top = if hard { [-34, -33, 13][g.next() as usize % 3] } else { pick(g, -34, 13) };
                let sig = if top == 13 { (1 << 63) + (sig >> 3) } else { sig }; // below 1.125·2^13
                f80(neg, sig, top)
            }
            Fun::Tanh => f80(neg, sig, if hard { [-34, -33, 4][g.next() as usize % 3] } else { pick(g, -34, 4) }),
            Fun::Asinh => {
                let band = [(-34, -1), (0, 12), (13, 70), (71, 16383)][g.next() as usize % 4];
                f80(neg, sig, if hard { [-34, -33, 16383][g.next() as usize % 3] } else { pick(g, band.0, band.1) })
            }
            Fun::Acosh => {
                if hard {
                    // 1 + k·2^-63 for k below 2^24.
                    let k = (g.next() >> 40).max(1);
                    f80(false, (1 << 63) + k, 0)
                } else {
                    let top = [pick(g, 0, 12), pick(g, 13, 70), pick(g, 71, 16383)][g.next() as usize % 3];
                    f80(false, if top == 0 { sig.max((1 << 63) + 1) } else { sig }, top)
                }
            }
            Fun::Atanh => {
                if hard {
                    // 1 − k·2^-64 for k below 2^24.
                    F80((u128::from(neg) << 79) | (16382u128 << 64) | u128::from(u64::MAX - (g.next() >> 40)))
                } else {
                    f80(neg, sig, pick(g, -34, -1))
                }
            }
        }
    }

    fn sweep(f: Fun, total: usize, seed: u64) -> Tally {
        let mut g = Rng(seed | 1);
        let mut tally = Tally::default();
        for k in 0..total {
            check(f, draw(f, k, &mut g), &mut tally);
        }
        tally
    }

    #[test]
    fn exact_differences_are_exact() {
        // x − 1 and 1 − |a| exactly, at the ends of their ranges.
        let n = crate::float::decode(f80(false, 1, 0)); // 1 + 2^-63
        assert_eq!(minus_one(&n), V { neg: false, m: 1 << 127, e: -190 });
        let n = crate::float::decode(f80(false, u64::MAX, 63)); // 2^64 − 1
        assert_eq!(minus_one(&n), norm(false, u128::from(u64::MAX) - 1, 0));
        let n = crate::float::decode(f80(false, (1 << 63) | 1, 64)); // 2^64 + 2
        assert_eq!(minus_one(&n), norm(false, (1u128 << 64) + 1, 0));
        let n = crate::float::decode(F80((16382u128 << 64) | u128::from(u64::MAX))); // 1 − 2^-64
        assert_eq!(one_minus(&n), Some(V { neg: false, m: 1 << 127, e: -191 }));
        let n = crate::float::decode(f80(true, 1 << 63, -34)); // -2^-34
        assert_eq!(one_minus(&n), Some(norm(false, (1u128 << 97) - (1 << 63), -97)));
    }

    #[test]
    fn heads_on_cores_agree_with_the_wide_route() {
        for (i, f) in FUNS.into_iter().enumerate() {
            let t = sweep(f, 2000, 0x9e37_79b9_7f4a_7c15 ^ i as u64);
            eprintln!("{f:?}: {} calls, {} undecided, {} refused, worst error 2^{:.1}", t.calls, t.undecided, t.refused, t.worst.log2());
            assert!(t.undecided * 100 <= t.calls, "{f:?}: {} of {} undecided", t.undecided, t.calls);
        }
    }

    /// The brief's sweep: 10^6 operands per function in the four modes, half of them in the
    /// function's hard region, with the fallback rate. `cargo xtask long-sweeps` runs it in release.
    #[test]
    #[ignore = "6x10^6 operands against the 384-bit route: cargo xtask long-sweeps runs it in release (nightly and release runs)"]
    fn heads_on_cores_agree_with_the_wide_route_long() {
        const TOTAL: usize = 1_000_000;
        let threads = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
        for (i, f) in FUNS.into_iter().enumerate() {
            let per = TOTAL.div_ceil(threads);
            let tallies: Vec<Tally> = std::thread::scope(|s| {
                let hs: Vec<_> = (0..threads)
                    .map(|t| s.spawn(move || sweep(f, per, 0x2545_f491_4f6c_dd1d ^ ((i * 1000 + t) as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15))))
                    .collect();
                hs.into_iter().map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p))).collect()
            });
            let mut all = Tally::default();
            for t in &tallies {
                all.calls += t.calls;
                all.undecided += t.undecided;
                all.refused += t.refused;
                all.worst = all.worst.max(t.worst);
            }
            eprintln!(
                "heads long {f:?}: {} operands, {} calls, {} undecided ({:.2e}), {} refused, worst error 2^{:.2}",
                per * threads,
                all.calls,
                all.undecided,
                all.undecided as f64 / all.calls as f64,
                all.refused,
                all.worst.log2()
            );
            assert!(all.undecided * 1000 <= all.calls);
        }
    }

    // powl on the cores (D-10.138): `z = y·ln|x|` from L and one product, E on the 128-bit `z`,
    // one rounding test with a bound that grows with `|z|`.

    /// The x87 value nearest `v` (a normal `f64`) with `low` in the 11 bits below its 53.
    fn f80_of(v: f64, low: u64) -> F80 {
        let b = v.to_bits();
        let mant = (b & ((1 << 52) - 1)) | (1 << 52);
        f80(v < 0.0, (mant << 11) | (low & 0x7ff), ((b >> 52) & 0x7ff) as i32 - 1023)
    }

    /// Operand pair `k` of the pow sweep and the result's sign: general (`x` in `2^±20`, `|y| < 64`),
    /// results near overflow and underflow (`|z|` in `[11340, 11410]`, past `exp_limit` too), `x` within
    /// `2^-40..2^-2` of 1 with `|z|` log-uniform in `[2^-70, 11300]` (L's error amplified most, and
    /// the results beside 1), and negative `x`
    /// with an integral `y` in `±60`.
    fn pow_draw(k: usize, g: &mut Rng) -> (F80, F80, bool) {
        let pick = |g: &mut Rng, lo: i32, hi: i32| lo + (g.next() % (hi - lo + 1) as u64) as i32;
        let unit = |g: &mut Rng| (g.next() >> 11) as f64 / (1u64 << 53) as f64; // [0, 1)
        let ln = |x: F80| {
            let n = crate::float::decode(x);
            wide::value(&n).to_f64().ln()
        };
        match k % 4 {
            0 => (f80(false, g.next(), pick(g, -20, 19)), f80(g.next() & 1 != 0, g.next(), pick(g, -30, 5)), false),
            1 => {
                let x = f80(false, g.next(), pick(g, -20, 19));
                let z = (if g.next() & 1 != 0 { 1.0 } else { -1.0 }) * (11340.0 + 70.0 * unit(g));
                let lx = ln(x);
                if lx.abs() < 1e-30 {
                    return (x, f80(false, g.next(), 0), false);
                }
                (x, f80_of(z / lx, g.next()), false)
            }
            2 => {
                let s = pick(g, 2, 40) as u32;
                let x = if g.next() & 1 != 0 {
                    f80(false, (1 << 63) + (g.next() >> s), 0)
                } else {
                    f80(false, u64::MAX - (g.next() >> s), -1)
                };
                let z = (if g.next() & 1 != 0 { 1.0 } else { -1.0 }) * f64::powf(2.0, 83.46 * unit(g) - 70.0);
                (x, f80_of(z / ln(x), g.next()), false)
            }
            _ => {
                let n = loop {
                    let n = pick(g, -60, 60);
                    if !(-1..=1).contains(&n) {
                        break n;
                    }
                };
                (f80(true, g.next(), pick(g, -20, 19)), f80_of(f64::from(n), 0), n & 1 != 0)
            }
        }
    }

    /// The composition against its stated bound (`wide::pow_err`), then the head in the four
    /// modes against the 384-bit route (`wide::pow_mp`, or the exact result where there is one);
    /// `undecided` counts the calls the rounding test sent to `mp`, `worst` is the largest error as
    /// a fraction of the bound.
    fn check_pow(x: F80, y: F80, neg: bool, tally: &mut Tally) {
        let (a, b) = (crate::float::decode(x), crate::float::decode(y));
        let ax = Num { neg: false, ..a };
        let z = wide::pow_z(&ax, &b);
        let k = z.e + 128;
        let zf = ((z.m >> 64) as u64 as f64) * f64::powi(2.0, z.e + 64);
        let reached = (-66..=14).contains(&k) && !(k >= 14 && zf > wide::exp_limit::<F80>());
        let r = if reached { exp(z) } else { None };
        if let Some(r) = r {
            let w = mp::exp(mp::ln_atanh(wide::value(&ax)).mul(wide::value(&b)));
            let rel = Mp::from_u128(false, r.m, i64::from(r.e)).sub(w).div(w).to_f64().abs();
            let lim = wide::pow_err(z) as f64 * f64::powi(2.0, -128);
            assert!(rel < lim, "pow {x:?} {y:?}: error 2^{:.2} above the bound 2^{:.2}", rel.log2(), lim.log2());
            tally.worst = tally.worst.max(rel / lim);
        } else if reached {
            tally.refused += 1;
        }
        for mode in MODES {
            tally.calls += 1;
            let want = wide::exact_power::<F80>(&ax, &b, neg, mode).unwrap_or_else(|| wide::pow_mp::<F80>(&ax, &b, neg, mode));
            let be = (want.0.0 >> 64) & 0x7fff;
            // An overflow the head settles from E's exponent is the largest finite value when rounded down.
            if be == 0 || be == 0x7fff || r.is_some_and(|r| r.e + 127 > 16383) {
                tally.outside += 1;
            } else if reached && r.and_then(|r| round_within::<F80>(r.signed(neg), mode, wide::pow_err(z))).is_none() {
                tally.undecided += 1;
            }
            assert_eq!(wide::pow(x, y, mode), want, "pow {x:?} {y:?} {mode:?}");
        }
    }

    fn pow_sweep(total: usize, seed: u64) -> Tally {
        let mut g = Rng(seed | 1);
        let mut tally = Tally::default();
        for k in 0..total {
            let (x, y, neg) = pow_draw(k, &mut g);
            check_pow(x, y, neg, &mut tally);
        }
        tally
    }

    #[test]
    fn wide_exp_argument_and_pow_bound() {
        // e^x for a 128-bit x: the low word's factor e^l of either sign, against the 384-bit exp.
        for (neg, e) in [(false, -114), (true, -114), (false, -140), (true, -170), (false, -197)] {
            let x = V { neg, m: (0xb504_f333_f9de_6484u128 << 64) | 0x597d_89b3_754a_be9f, e };
            let r = exp(x).unwrap();
            let w = mp::exp(Mp::from_u128(neg, x.m, i64::from(e)));
            let rel = Mp::from_u128(false, r.m, i64::from(r.e)).sub(w).div(w).to_f64().abs();
            assert!(rel < f64::powf(2.0, -110.3), "e^{x:?}: 2^{:.2}", rel.log2());
        }
        // The bound grows with |z|: 2^(k + 25) units for |z| < 2^k, the constant 2^18 + 4 below.
        assert_eq!(wide::pow_err(V { neg: false, m: 1 << 127, e: 14 - 128 }), (1 << 39) + (1 << 18) + 4);
        assert_eq!(wide::pow_err(V { neg: true, m: 1 << 127, e: -30 - 128 }), 1 + (1 << 18) + 4);
    }

    #[test]
    fn pow_on_cores_agrees_with_the_wide_route() {
        let t = pow_sweep(4000, 0x51_7cc1_b727_220a);
        eprintln!("pow: {} calls, {} undecided, {} outside the normal range, {} refused, worst error {:.3} of the bound", t.calls, t.undecided, t.outside, t.refused, t.worst);
        assert!(t.undecided * 100 <= t.calls, "pow: {} of {} undecided", t.undecided, t.calls);
    }

    /// The brief's sweep: 10^6 operand pairs in the four modes (a quarter in each class of
    /// `pow_draw`), with the fallback rate. `cargo xtask long-sweeps` runs it in release.
    #[test]
    #[ignore = "10^6 operand pairs against the 384-bit route: cargo xtask long-sweeps runs it in release (nightly and release runs)"]
    fn pow_on_cores_agrees_with_the_wide_route_long() {
        const TOTAL: usize = 1_000_000;
        let threads = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
        let per = TOTAL.div_ceil(threads);
        let tallies: Vec<Tally> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..threads)
                .map(|t| s.spawn(move || pow_sweep(per, 0x2545_f491_4f6c_dd1d ^ ((7000 + t) as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15))))
                .collect();
            hs.into_iter().map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p))).collect()
        });
        let mut all = Tally::default();
        for t in &tallies {
            all.calls += t.calls;
            all.undecided += t.undecided;
            all.refused += t.refused;
            all.worst = all.worst.max(t.worst);
            all.outside += t.outside;
        }
        eprintln!(
            "pow long: {} operand pairs, {} calls, {} undecided ({:.2e}), {} outside the normal range, {} refused, worst error {:.3} of the bound",
            per * threads,
            all.calls,
            all.undecided,
            all.undecided as f64 / all.calls as f64,
            all.outside,
            all.refused,
            all.worst
        );
        assert!(all.undecided * 1000 <= all.calls);
    }
}
