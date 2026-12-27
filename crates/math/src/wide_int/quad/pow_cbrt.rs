//! The integer fixed-point first tier of binary128 `pow` and `cbrt` (spec §10.3, D-10.52).
//!
//! * `pow`: computes `z = y·ln|x|` in 192-bit `QVal` (`< 2^-145.8` relative), then `±e^z` via
//!   [`super::explog::exp_q_wide`] (`< 2^-150` relative). `ln|x|`'s relative error amplifies by
//!   `|z| < 2^k` into an absolute error `< 2^(k - 145.8)` on `z` and therefore a relative error
//!   `< 2^(k - 145.7) + 2^-150` on `e^z`, which [`pow_err`] hands to
//!   [`super::explog::round_exp_signed`]. At `|z| < 2^14` this still leaves >= 18 guard bits.
//! * `cbrt`: splits `|x| = M·2^(3q)` with `M` in `[1, 8)` exact in `W3` (units `2^-188`), seeds
//!   `y0 ≈ M^(1/3)` and `v0 ≈ 1/(3y0^2)` in `f64` (within `2^-52.4`), runs two integer Newton
//!   refinements in `u128` and `W3` (`< 2^-151` relative), and tests rounding at `B = 140`.
//!   Exact cubes land within `2^-151` of a representable value and are refused cleanly.

use super::explog::{ERR, QVal, exp_q_wide, ln_w3, mul_q, normalize, round_exp_signed, unpack_f128};
use super::{W3, mul32, round_within};
use crate::float::{Float, Num};
use crate::status::{Rounding, Status};
use crate::wide_int::{M64, big_u64, mul_wide};

/// `11436.0` in units `2^-50`, strictly above `exp_limit::<F128>() = 11435.54...`.
const F128_EXP_LIMIT_SAFE_Q50: u64 = 0xb2b0_0000_0000_0000;

/// Error bound of `pow` in units of the 192-bit significand's last place for `|z| < 2^k`
/// (`k <= 14`): `2^(k + 48) + 2^44 + 16` (`2^(k - 144) + 2^-148` relative, > 3x above proved).
#[inline(always)]
fn pow_err(k: i32) -> u128 {
    let sh = (48 + k).max(0) as u32;
    (1u128 << sh) + (1u128 << 44) + 16
}

/// `±|x|^y` rounded into `F` (binary128) in `mode` for positive finite `ax != 1` and finite
/// nonzero `b`, after special and exact dyadic cases are settled.
pub(crate) fn pow<F: Float>(ax: &Num, b: &Num, neg: bool, mode: Rounding) -> Option<(F, Status)> {
    if F::PREC != 113 || F::EXPLICIT {
        return None;
    }
    let (am, ae) = unpack_f128(ax)?;
    let (bm, be) = unpack_f128(b)?;
    let lx = ln_w3(W3 { h: am << 15, l: 0 }, ae - 79)?;
    let z = mul_q(lx, QVal::from_norm(b.neg, bm, be));
    let k = z.e + 192; // |z| in [2^(k-1), 2^k)
    if k <= -116 {
        return Some(crate::wide::near_one(neg, !z.neg, mode));
    }
    if k > 14 || (k == 14 && (z.m.h >> 64) as u64 > F128_EXP_LIMIT_SAFE_Q50) {
        return Some(if z.neg { crate::elem::underflow(neg, mode) } else { crate::elem::overflow(neg, mode) });
    }
    let r = exp_q_wide(z)?;
    round_exp_signed::<F>(neg, r.m, r.e, mode, pow_err(k))
}

/// Chebyshev degree-3 approximation of `u^(1/3)` on `[1, 2]` and `2^(1/3)`, `2^(2/3)`.
const CBRT_C0: f64 = f64::from_bits(0x3ff2_32dc_e1cb_6a78);
const CBRT_C1: f64 = f64::from_bits(0x3fc0_8b32_c79e_6525);
const CBRT_C2: f64 = f64::from_bits(0xbf7e_35c8_cb11_1c60);
const CBRT_C3: f64 = f64::from_bits(0x3f47_02d5_51bd_f691);
const CBRT2_1: f64 = f64::from_bits(0x3ff4_28a2_f98d_728b);
const CBRT2_2: f64 = f64::from_bits(0x3ff9_65fe_a53d_6e3d);
const TWO62: f64 = (1u64 << 62) as f64;
const TWO65: f64 = (1u128 << 65) as f64;
const TWO_M52: f64 = 1.0 / (1u64 << 52) as f64;

/// `cbrt(|x|)` as `(M, E)` with `M` in `[2^191, 2^192)`, within `2^-151` relative.
fn cbrt_kernel(n: &Num) -> Option<(W3, i32)> {
    let (m, e) = unpack_f128(n)?;
    let top = e + 112;
    let q = top.div_euclid(3);
    let rem = top.rem_euclid(3) as u32;
    // M = m·2^(rem - 112) in [1, 8), exact in W3 at units 2^-188: m << (76 + rem) = m << (12 + rem) in h.
    let m_w3 = W3 { h: m << (12 + rem), l: 0 };
    // f64 seed y0 in [1, 2] within 2^-52.4, and v0 = 1/(3*y0^2) within 2^-50.5.
    let u = ((m >> 60) as u64 as i64 as f64) * TWO_M52;
    let mf = u * f64::from(1u32 << rem);
    let t = 2.0 * u - 3.0;
    let t2 = t * t;
    let scale = match rem {
        0 => 1.0,
        1 => CBRT2_1,
        _ => CBRT2_2,
    };
    let mut y = (CBRT_C0 + CBRT_C1 * t + CBRT_C2 * (2.0 * t2 - 1.0) + CBRT_C3 * t * (4.0 * t2 - 3.0)) * scale;
    let y3 = y * y * y;
    y = y * (y3 + 2.0 * mf) / (2.0 * y3 + mf);
    y -= (y * y * y - mf) / (3.0 * y * y);
    let y0 = big_u64(y * TWO62); // units 2^-62
    let v0 = big_u64((1.0 / (3.0 * y * y)) * TWO65); // units 2^-65
    // Step 1 (52 -> 101 bits): y0^3 exact in units 2^-188.
    let y0u = u128::from(y0);
    let y0_2 = y0u * y0u;
    let p_lo = (y0_2 & M64) * y0u;
    let y0_3 = W3 { h: (y0_2 >> 64) * y0u + (p_lo >> 64), l: p_lo as u64 }.shl(2);
    let (r0_neg, r0_w3) = if (m_w3.h, m_w3.l) >= (y0_3.h, y0_3.l) {
        (false, m_w3.sub(y0_3))
    } else {
        (true, y0_3.sub(m_w3))
    };
    let r0_abs = (r0_w3.h << 48) | u128::from(r0_w3.l >> 16); // units 2^-172
    let d0 = mul_wide(r0_abs, v0) >> 47; // units 2^-126
    let y1 = if r0_neg { (y0u << 64) - d0 } else { (y0u << 64) + d0 };
    // Step 2 (101 -> 151+ bits): y1^3 in units 2^-187 via exact 256-bit y1^2.
    let (y1h, y1l) = (y1 >> 64, y1 & M64);
    let mid = y1h * y1l;
    let (sq_lo, c) = (y1l * y1l).overflowing_add(mid << 65);
    let sq_hi = y1h * y1h + (mid >> 63) + u128::from(c);
    let s_w3 = W3 { h: (sq_hi << 1) | (sq_lo >> 127), l: ((sq_lo >> 63) & M64) as u64 }; // units 2^-189
    let y1_3 = mul32(s_w3, y1); // units 2^-187
    let m_187 = m_w3.shr(1);
    let (r1_neg, r1_w3) = if (m_187.h, m_187.l) >= (y1_3.h, y1_3.l) {
        (false, m_187.sub(y1_3))
    } else {
        (true, y1_3.sub(m_187))
    };
    let r1_abs = (r1_w3.h << 64) | u128::from(r1_w3.l); // units 2^-187
    let d1 = mul_wide(r1_abs, v0) << 2; // units 2^-190
    let (y1_w3, d1_w3) = (W3 { h: y1, l: 0 }, W3 { h: d1 >> 64, l: d1 as u64 });
    let y2 = if r1_neg { y1_w3.sub(d1_w3) } else { y1_w3.add(d1_w3) };
    let (ym, l) = normalize(y2);
    Some((ym, q - 190 - l as i32))
}

/// `cbrt(x)` rounded into `F` (binary128) in `mode` for finite nonzero `x`; exact cubes and
/// undecided ties return `None` for the 384-bit route.
pub(crate) fn cbrt<F: Float>(n: &Num, mode: Rounding) -> Option<(F, Status)> {
    if F::PREC != 113 || F::EXPLICIT {
        return None;
    }
    let (ym, ye) = cbrt_kernel(n)?;
    round_within::<F>(n.neg, ym, ye, mode, ERR)
}

#[cfg(test)]
mod tests {
    // Spec clause: §10.3 (_Float128 powf128/cbrtf128 correctly rounded in the four directions, D-10.19).
    use super::super::super::tests::{MODES, Rng, Tally};
    use super::super::explog::B;
    use super::super::tests::value;
    use super::*;
    use crate::float::{self, F128, Kind};
    use crate::mp::{self, Mp};
    use crate::wide;

    fn fin(neg: bool, sig: u128, exp: i32) -> Num {
        Num { neg, kind: Kind::Finite, sig, exp }
    }

    fn r128(g: &mut Rng) -> u128 {
        (u128::from(g.next()) << 64) | u128::from(g.next())
    }

    fn f128_of(v: f64) -> F128 {
        float::convert::<f64, F128>(v, Rounding::Nearest).0
    }

    #[test]
    fn pow_agrees_with_mp_across_bands_and_edges() {
        let mut g = Rng(0x517c_c1b7_2722_0a95);
        let mut tally = Tally::default();
        for i in 0..400 {
            let (ax, b, neg) = match i % 4 {
                0 => {
                    let xtop = -40 + (g.next() % 81) as i32;
                    let ytop = -25 + (g.next() % 31) as i32;
                    (
                        fin(false, ((r128(&mut g) >> 15) | (1 << 112)) | 1, xtop - 112),
                        fin(g.next() & 1 != 0, ((r128(&mut g) >> 15) | (1 << 112)) | 1, ytop - 112),
                        false,
                    )
                }
                1 => {
                    // x near 1, moderate or huge y.
                    let shift = 16 + (g.next() % 90) as u32;
                    let d = (r128(&mut g) >> shift) | 1;
                    let ax = if g.next() & 1 != 0 {
                        fin(false, (1 << 112) + d, -112)
                    } else {
                        fin(false, (1 << 113) - d, -113)
                    };
                    let ytop = -30 + (g.next() % 80) as i32;
                    (ax, fin(g.next() & 1 != 0, (r128(&mut g) >> 15) | (1 << 112), ytop - 112), false)
                }
                2 => {
                    // Overflow / underflow / subnormal boundary via x ≈ 2, y near +-16400.
                    let ax = fin(false, ((1 << 112) + (r128(&mut g) >> 100)) | 1, -111);
                    let yneg = g.next() & 1 != 0;
                    let y_int = 16370u128 + u128::from(g.next() % 130);
                    let b = fin(yneg, (y_int << 98) | (r128(&mut g) >> 30) | 1, -98);
                    (ax, b, false)
                }
                _ => {
                    // Negative base with odd or even integer exponent.
                    let xtop = -20 + (g.next() % 41) as i32;
                    let y_int = 3 + (g.next() % 50) as i64;
                    let yneg = g.next() & 1 != 0;
                    let b = float::decode(f128_of(if yneg { -(y_int as f64) } else { y_int as f64 }));
                    (fin(false, ((r128(&mut g) >> 15) | (1 << 112)) | 1, xtop - 112), b, (y_int & 1) != 0)
                }
            };
            for mode in MODES {
                tally.calls += 1;
                let want = wide::exact_power::<F128>(&ax, &b, neg, mode)
                    .unwrap_or_else(|| wide::pow_mp::<F128>(&ax, &b, neg, mode));
                match pow::<F128>(&ax, &b, neg, mode) {
                    Some(got) => assert_eq!(got, want, "pow {ax:?} {b:?} neg={neg} {mode:?}"),
                    None => tally.undecided += 1,
                }
            }
        }
        // Subnormal base and tiny z (near_one).
        let sub = fin(false, 7, -16494);
        let half_ish = fin(false, (1 << 112) + 3, -113);
        let tiny_y = fin(false, 1 << 112, -260);
        for (ax, b) in [(sub, half_ish), (fin(false, (1 << 112) + 1, -112), tiny_y)] {
            for mode in MODES {
                let want = wide::pow_mp::<F128>(&ax, &b, false, mode);
                let got = pow::<F128>(&ax, &b, false, mode);
                assert_eq!(got, Some(want), "pow special {ax:?} {b:?} {mode:?}");
            }
        }
        assert!(tally.undecided * 100 <= tally.calls, "pow: {} of {} undecided", tally.undecided, tally.calls);
    }

    #[test]
    fn cbrt_agrees_with_mp_and_refuses_exact_cubes() {
        let mut g = Rng(0x3c6e_f372_fe94_f82b);
        let mut tally = Tally::default();
        // Exact cubes must be refused so wide::cbrt returns Status::OK.
        for v in [1.0, -1.0, 8.0, -8.0, 27.0, -27.0, 0.125, -0.125, 1000.0, 15625.0] {
            let n = float::decode(f128_of(v));
            for mode in MODES {
                assert!(cbrt::<F128>(&n, mode).is_none(), "exact cube {v} {mode:?} not refused");
            }
        }
        // Subnormal exact cube 2^-16494 = (2^-5498)^3 must also be refused.
        let sub_cube = fin(false, 1, -16494);
        for mode in MODES {
            assert!(cbrt::<F128>(&sub_cube, mode).is_none(), "subnormal exact cube not refused");
        }
        // Near-exact cubes, extremes, and random operands across all exponents.
        let mut ops = vec![
            fin(false, (27u128 << 108) + 1, -108),
            fin(false, (27u128 << 108) - 1, -108),
            fin(true, (27u128 << 108) + 1, -108),
            fin(false, (1u128 << 113) - 1, -110), // just below 8
            fin(false, (1u128 << 112) + 1, -112), // just above 1
            fin(false, 2, -16494),                // subnormal non-cube
            fin(false, (1u128 << 113) - 1, 16271), // FLT128_MAX
            fin(true, (1u128 << 113) - 1, 16271),
        ];
        for i in 0..600 {
            let n = if i % 6 == 0 {
                let sh = 16 + (g.next() % 111) as u32;
                fin(i & 1 != 0, (r128(&mut g) >> sh) | 1, -16494)
            } else {
                let top = match i % 6 {
                    1 => -5000 + (g.next() % 5000) as i32,
                    2 => -2 + (g.next() % 6) as i32,
                    3 => 10 + (g.next() % 1000) as i32,
                    4 => 16000 + (g.next() % 380) as i32,
                    _ => -16382 + (g.next() % 32765) as i32,
                };
                let sig = ((r128(&mut g) >> 15) | (1 << 112)) | 1;
                fin(i & 1 != 0, sig, top - 112)
            };
            ops.push(n);
        }
        for n in &ops {
            let top = i64::from(n.top());
            let q = top.div_euclid(3);
            let m = Mp::from_u128(false, n.sig, i64::from(n.exp)).ldexp(-3 * q);
            let mut r = Mp::from_f64(m.to_f64().cbrt());
            for _ in 0..4 {
                let r2 = r.sqr();
                r = r.sub(r2.mul(r).sub(m).div(r2.mul_u64(3)));
            }
            let want = if n.neg { r.ldexp(q).neg() } else { r.ldexp(q) };
            let approx = cbrt_kernel(n);
            assert!(approx.is_some(), "cbrt_kernel returned None for {n:?}");
            if let Some((ym, ye)) = approx {
                let rel = value(n.neg, ym, ye).sub(want).div(want).to_f64().abs();
                assert!(rel < (-f64::from(B)).exp2(), "cbrt {n:?}: error 2^{:.2}", rel.log2());
                tally.worst = tally.worst.max(rel);
            }
            for mode in MODES {
                tally.calls += 1;
                match cbrt::<F128>(n, mode) {
                    Some(got) => assert_eq!(got, mp::round::<F128>(want, mode), "cbrt {n:?} {mode:?}"),
                    None => tally.undecided += 1,
                }
            }
        }
        assert!(tally.undecided * 100 <= tally.calls, "cbrt: {} of {} undecided", tally.undecided, tally.calls);
    }
}
