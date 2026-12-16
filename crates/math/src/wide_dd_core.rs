//! The double-double exponential core of the x87 `long double` heads, FMA build (spec §10.3,
//! D-10.139, D-10.141): `e^x`, `2^x` and `10^x` within `2^-96` relative as a 128-bit fixed-point result, rounded by
//! the integer rounding test of [`crate::wide_int`]. It runs in the caller's MXCSR: no step reads
//! or depends on the rounding direction, and FTZ and DAZ change nothing because no operand or
//! result is subnormal. The SSE2 baseline keeps the integer kernel ([`crate::wide_int_el`]).
//!
//! Method: Tang's table method (ACM TOMS 15(2), 1989) with the integer tier's reduction (step E1
//! of [`crate::wide_int_el`]), the series in double-double arithmetic with fused products
//! (error-free transformations in any rounding direction: Boldo, Graillat and Muller, ACM TOMS
//! 44(1), 2017).
//!
//! Proof (`u = 2^-52`, the relative error of one operation in any direction; no underflow below).
//! D0. Any direction: a product's error `ab − ∘(ab)` is a multiple of `ulp(a)·ulp(b)` below
//!     `ulp(∘(ab))`, so a `double`: the fused `two_prod` is exact. For `|a| >= |b|`, `s = ∘(a + b)`
//!     and `z = ∘(s − a)` is exact (`s` lies in `[a, 2a]`, or in `[a/2, a]` by Sterbenz, or `a + b`
//!     is exact), so `(s, ∘(b − z))` is `a + b` within `u·ulp(s) <= 2^-104·|s|`.
//! D1. E1 gives `k`, the sign of `r` and `|r| <= 2^-8.5` in units `2^-136`, `x = k·ln2/128 + r`
//!     within `2^-114.4`. Its top 106 bits make `rh + rl` (each exact, `|rl| <= u·|rh|`): `r`
//!     within `2^-113.4`.
//! D2. `t = 1/5! + rh·(1/6! + … + rh·1/9!)`, four fused steps: within `2^-58.2` of the series'
//!     `Σ_(i>=5) r^(i−5)/i!` (`u·(1/5!)·1.02` evaluation, `2^-53/5!` coefficients, `2^-64.4`
//!     truncation, `rh` for `r` below `2^-70`).
//! D3. `P_i = 1/i! + r·P_(i+1)` for `i = 4, 3, 2, 1` (`P_5 = t`), each one step: `two_prod(rh,
//!     P_h)` exact, its sum with `1/i!` by D0 (`|r·P_(i+1)| < 2^-8.5·|1/i!|`), the low parts
//!     `fma(rh, P_l, fma(rl, P_h, c_l))`, the product's error and the sum's error added: four
//!     roundings of values below `2^-51.3·|P_i|` and D0's `2^-104`, the constant's `2^-106`:
//!     `2^-100.9·|P_i|` plus `|r|` times `P_(i+1)`'s error. `P_4` within `2^-66.8`, `P_3`
//!     `2^-75.3`, `P_2` `2^-83.8`, `P_1` `2^-92.3`; each `|P_l| <= 2^-51.3·|P_h|`.
//! D4. `E = r·P_1 = e^r − 1`: one product as in D3: within `2^-100.6` (`|r|` times `P_1`'s
//!     error dominates).
//! D5. `z = T + T·E`, `T = 2^(j/128)` as a double-double within `2^-106` relative: `two_prod(T_h,
//!     E_h)`, D0 with `T_h` (`|T·E| < 2^-7.5·T_h`), the low parts `fma(T_h, E_l, fma(T_l, E_h,
//!     T_l))`: `z` within `2^-99.6` relative of `2^(j/128)·e^r`, so `e^x = 2^(k >> 7)·z` within
//!     `2^-99.5` with D1.
//! D6. `z_h + z_l` in units `2^(ez − 126)` (`z_l`'s bits below the unit dropped, `2^-125`
//!     relative), normalised to `[2^127, 2^128)`: [`ERR`] holds `2^-96` with room.
//! Range: every value above is zero or of magnitude `2^-400` or more (`|r| >= 2^-136` when not
//! zero), so no step is subnormal.
//! `2^x` and `10^x` are `e^y`, `y = x·ln 2` or `x·ln 10`: E1 reduces `y` from `x` with their
//! constants ([`crate::wide_int_el::exp_scale`]) within the same `2^-114.4` wherever the result
//! is normal (`|x| < 2^12.3` for `10^x`; `128` is exact), and D2-D6 do not depend on the
//! constant. Results outside the normal range are refused by the rounding test.

#![allow(
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::as_conversions,
    clippy::indexing_slicing
)] // fixed-point words, exponents and table indices of bounded range (each noted where it is formed)

use crate::dd;

/// The rounding test's bound in units of the 128-bit significand's last place: `2^-96` relative
/// (proved `2^-99.5`, step D5) plus the truncation of step D6.
pub(crate) const ERR: u64 = (1 << 32) + 4;

/// `±|r|` (units `2^-136`, below `2^128`) as `rh + rl` from its top 106 bits (step D1).
#[inline(always)]
fn split_r(a: u128, neg: bool) -> (f64, f64) {
    if a == 0 {
        return (0.0, 0.0);
    }
    let lz = a.leading_zeros() as i32; // 0..=127
    let top = a << lz;
    let hi = (top >> 75) as u64; // 53 bits, exact as f64
    let lo = (top >> 22) as u64 & ((1 << 53) - 1);
    let (rh, rl) = (hi as f64 * dd::pow2(-61 - lz), lo as f64 * dd::pow2(-114 - lz));
    if neg { (-rh, -rl) } else { (rh, rl) }
}

/// `zh + zl` (`zh` in `[0.99, 2)`, `|zl| <= 2^-51·zh`) as `(M, E)`, `M·2^E` with `M` in
/// `[2^127, 2^128)` (step D6).
#[inline(always)]
fn to_fix(zh: f64, zl: f64) -> (u128, i32) {
    const MANT: u64 = (1 << 52) - 1;
    let b = zh.to_bits();
    let ez = ((b >> 52) & 0x7ff) as i32 - 1023;
    let m0 = u128::from((b & MANT) | 1 << 52) << 74;
    let lb = zl.to_bits();
    let fl = ((lb >> 52) & 0x7ff) as i32;
    // zl below 2^-1022 (zero included) is far below the unit 2^(ez - 126).
    let v = if fl == 0 {
        0
    } else {
        let ml = u128::from((lb & MANT) | 1 << 52);
        let sh = fl - 1023 - ez + 74; // at most 23
        if sh >= 0 { ml << sh } else { ml.checked_shr((-sh) as u32).unwrap_or(0) }
    };
    let m = if lb >> 63 != 0 { m0 - v } else { m0 + v };
    let l = m.leading_zeros(); // 0..=2
    (m << l, ez - 126 - l as i32)
}

/// The core (steps D1-D6) over the arithmetic's exact product and fused multiply-add.
macro_rules! core {
    ($(#[$a:meta])*; $prod:path; $fma:path) => {
        /// One series step (D3): `c + r·p` for `r = rh + rl`, `p = (ph, pl)`, `c = (ch, cl)`.
        $(#[$a])*
        #[inline]
        fn step(rh: f64, rl: f64, (ph, pl): (f64, f64), (ch, cl): (f64, f64)) -> (f64, f64) {
            let m = $prod(rh, ph);
            let s = ch + m.hi;
            let se = m.hi - (s - ch);
            (s, se + (m.lo + $fma(rh, pl, $fma(rl, ph, cl))))
        }

        /// `e^x`, `2^x` or `10^x` for `x = ±m·2^e` (`2^-70 <= |x| < 2^14`; `(c, cs)` from
        /// `exp_scale`) as `(M, E)`: `M·2^E` within the bound of `M`'s
        /// last place (`super::ERR`), `M` in `[2^127, 2^128)`; `None` outside that range.
        $(#[$a])*
        #[inline]
        pub(crate) fn exp(neg: bool, m: u64, e: i32, c: u128, cs: i32) -> Option<(u128, i32)> {
            let (k, rneg, a) = crate::wide_int_el::exp_reduce(neg, m, e, c, cs)?;
            let (rh, rl) = super::split_r(a, rneg);
            let f = f64::from_bits;
            let t = $fma(rh, $fma(rh, $fma(rh, $fma(rh, f(T::WD_E9), f(T::WD_E8)), f(T::WD_E7)), f(T::WD_E6)), f(T::WD_E5));
            let p = step(rh, rl, (t, 0.0), (f(T::WD_E4[0]), f(T::WD_E4[1])));
            let p = step(rh, rl, p, (f(T::WD_E3[0]), f(T::WD_E3[1])));
            let p = step(rh, rl, p, (0.5, 0.0));
            let (ph, pl) = step(rh, rl, p, (1.0, 0.0));
            let em = $prod(rh, ph);
            let el = em.lo + $fma(rh, pl, rl * ph); // E = r·P_1 (D4)
            let tt = T::WD_EXP2T[(k & 127) as usize];
            let (th, tl) = (f(tt[0]), f(tt[1]));
            let zm = $prod(th, em.hi);
            let zh = th + zm.hi;
            let ze = zm.hi - (zh - th);
            let zl = ze + (zm.lo + $fma(th, el, $fma(tl, em.hi, tl))); // D5
            let (mm, ee) = super::to_fix(zh, zl);
            Some((mm, ee + (k >> 7) as i32))
        }
    };
}

/// The FMA build. Callable only on a CPU with FMA whose AVX state the OS saves (the boundary
/// selects it once at load, D-10.50).
// ARCH(x86_64): the run-time FMA build (D-10.50); FMA is base ISA on aarch64, so one build there
#[cfg(target_arch = "x86_64")]
pub(crate) mod fused {
    use crate::coeffs::tables as T;
    use crate::dd;

    /// `a·b + c` rounded once.
    #[target_feature(enable = "fma")]
    #[inline]
    fn fma(a: f64, b: f64, c: f64) -> f64 {
        // ARCH(x86_64): the scalar FMA intrinsic (vfmadd)
        use core::arch::x86_64::{_mm_cvtsd_f64, _mm_fmadd_sd, _mm_set_sd};
        _mm_cvtsd_f64(_mm_fmadd_sd(_mm_set_sd(a), _mm_set_sd(b), _mm_set_sd(c)))
    }

    core!(#[target_feature(enable = "fma")]; dd::two_prod_fma; fma);
}

/// The same core with Dekker's product and a software fused multiply-add: in round to nearest
/// it returns the FMA build's results bit for bit (both operations are exact or correctly
/// rounded), so the tests run it without the instruction.
#[cfg(test)]
mod soft {
    use crate::coeffs::tables as T;
    use crate::dd;
    use crate::status::Rounding;

    fn fma(a: f64, b: f64, c: f64) -> f64 {
        crate::fused::fma(a, b, c, Rounding::Nearest).0
    }

    core!(; dd::two_prod; fma);
}

#[cfg(test)]
mod tests {
    // Spec clause: §10.3 (x87 expl, exp2l and exp10l correctly rounded in the four directions,
    // D-10.19); the core's bound (D-10.141).
    use super::*;
    use crate::float::{Float, F80};
    use crate::mp::{self, Mp};
    use crate::status::Rounding;
    use crate::wide_dd::Kernel;
    use crate::wide_int_el::exp_scale;

    /// The kernels on the core, the largest binade of `|x|` each is checked to (normal results;
    /// the edges of step E1 reach `2^13`) and its 384-bit route.
    type Route = fn(F80, Rounding) -> (F80, crate::status::Status);
    const KERNELS: [(Kernel, i32, Route); 3] = [
        (Kernel::Exp, 13, crate::wide::exp),
        (Kernel::Exp2, 13, crate::wide::exp2),
        (Kernel::Exp10, 11, crate::wide::exp10),
    ];

    /// `y = x·ln 2` (`2^x`) or `x·ln 10` (`10^x`): the function is `e^y`.
    fn arg(k: Kernel, x: Mp) -> Mp {
        match k {
            Kernel::Exp2 => x.mul(mp::ln2()),
            Kernel::Exp10 => x.mul(mp::ln10()),
            _ => x,
        }
    }

    /// `|approx − f(x)|` relative, as a power of two, for `x = ±m·2^e`.
    fn err_log2(k: Kernel, neg: bool, m: u64, e: i32) -> Option<f64> {
        let (c, cs) = exp_scale(k);
        let (mm, ee) = soft::exp(neg, m, e, c, cs)?;
        let x = Mp::from_u128(neg, u128::from(m), i64::from(e));
        let want = mp::exp(arg(k, x));
        let got = Mp::from_u128(false, mm, i64::from(ee));
        let d = got.sub(want).abs().div(want);
        Some(if d.is_zero() { -400.0 } else { d.to_f64().log2() })
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    /// The bound of step D5 holds for each kernel on random operands of every binade and on the
    /// reduction's edges: `|r|` at its largest (`y` near `(k + 1/2)·ln2/128`), `r` near zero (`y`
    /// near a multiple of `ln2/128`) and each table index.
    #[test]
    fn core_bound_holds_on_the_reduction_edges() {
        for (k, top, _) in KERNELS {
            let mut g = Rng(0x9e37_79b9_7f4a_7c15);
            let mut worst = f64::NEG_INFINITY;
            let mut check = |neg: bool, m: u64, e: i32| {
                if let Some(b) = err_log2(k, neg, m | 1 << 63, e) {
                    worst = worst.max(b);
                }
            };
            for _ in 0..4000 {
                let e = (g.next() % (top + 70) as u64) as i32 - 133; // |x| from 2^-70 to 2^top
                check(g.next() & 1 != 0, g.next(), e);
            }
            // y = (j + h/128)·ln2/128 for h near 0 and 1/2, every j of the first and a far period:
            // x = y/s (s = 1, ln 2, ln 10), its 64 leading bits, one unit either way.
            for j in (0..256i64).chain(1_000_000..1_000_256) {
                for h in [0i64, 1, -1, 64, 63, 65] {
                    let y = Mp::from_i64(128 * j + h).abs().mul(mp::ln2()).div_u64(16384);
                    let x = y.div(arg(k, Mp::from_i64(1)));
                    if x.is_zero() {
                        continue;
                    }
                    let ex = x.to_exact();
                    let (m, e) = ((ex.sig >> 64) as u64, ex.exp + 64);
                    let m = m.wrapping_add(g.next() % 3).wrapping_sub(1) | 1 << 63;
                    check(false, m, e);
                    check(true, m, e);
                }
            }
            assert!(worst < -99.0, "{k:?}: core error 2^{worst:.2} above the proved 2^-99.5");
        }
    }

    /// `expl`, `exp2l` and `exp10l` through the core and the integer rounding test agree with the
    /// 384-bit route in all four directions, or refuse.
    #[test]
    fn exp_through_the_core_is_correctly_rounded_in_every_direction() {
        const MODES: [Rounding; 4] = [Rounding::Nearest, Rounding::Down, Rounding::Up, Rounding::Zero];
        for (k, top, route) in KERNELS {
            let (c, cs) = exp_scale(k);
            let mut g = Rng(0x2545_f491_4f6c_dd1d);
            let (mut done, mut refused) = (0u32, 0u32);
            let mut xs: Vec<(bool, u64, i32)> =
                (0..3000).map(|_| (g.next() & 1 != 0, g.next() | 1 << 63, (g.next() % (top + 70) as u64) as i32 - 133)).collect();
            // ±2^-j and ±(1 + 2^-40)·2^-j, j = 48..69: e^x within 2^-97 of 1 + x (refuse or round right).
            for j in 48..70 {
                for neg in [false, true] {
                    xs.extend([(neg, 1 << 63, -63 - j), (neg, 1 << 63 | 1 << 23, -63 - j)]);
                }
            }
            for (neg, m, e) in xs {
                let x = F80::from_bits((u128::from(neg) << 79) | ((e + 63 + 16383) as u128) << 64 | u128::from(m));
                let Some((mm, ee)) = soft::exp(neg, m, e, c, cs) else { continue };
                for mode in MODES {
                    let want = route(x, mode);
                    match crate::wide_int::round_within::<F80>(false, mm, ee, mode, ERR) {
                        Some((v, _)) => {
                            assert_eq!(v.to_bits(), want.0.to_bits(), "{k:?}({x:?}) {mode:?}");
                            done += 1;
                        }
                        None => refused += 1,
                    }
                }
            }
            assert!(done > 10_000 && refused < 400, "{k:?}: {done} decided, {refused} refused");
        }
        // ±2^-j, j = 52..63: e^x lies within 2^-105 relative of the representable 1 ± 2^-j,
        // inside the bound, so the test must refuse it in every direction.
        let (c, cs) = exp_scale(Kernel::Exp);
        for j in 52..64 {
            for neg in [false, true] {
                let (mm, ee) = soft::exp(neg, 1 << 63, -63 - j, c, cs).unwrap_or((0, 0));
                for mode in MODES {
                    let r = crate::wide_int::round_within::<F80>(false, mm, ee, mode, ERR);
                    assert!(r.is_none(), "e^(±2^-{j}) {mode:?} decided inside the bound");
                }
            }
        }
    }
}
