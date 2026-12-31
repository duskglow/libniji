//! The `double` exp/log fast paths' two builds (D-10.25): the FMA build and
//! the baseline must return the same results bit for bit, so a random sample goes through both
//! (forced by `selftest::set_math_fma`) and through the accurate path. Clause: s10_0_f_0 (the
//! functions are correctly rounded in every build).

// Sample generation is bit-level arithmetic on bounded values; indexing is over equal-length vectors.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::as_conversions)]
// exp/log are libniji's own C entries (m::exp, m::log): keep LLVM from treating them as builtins.
#![no_builtins]

use niji_boundary::posix::s10_math_gen as m;
use niji_boundary::selftest;
use niji_math::real::Real;
use niji_math::status::Rounding;

/// xorshift64: a fixed, reproducible sample.
fn next(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

fn both(f: extern "C" fn(f64) -> f64, exact: fn(f64) -> f64, xs: &[f64]) -> usize {
    assert!(selftest::set_math_fma(true));
    assert!(selftest::math_fma(), "set_math_fma(true) did not select the FMA build");
    let fused: Vec<u64> = xs.iter().map(|&x| f(x).to_bits()).collect();
    assert!(selftest::set_math_fma(false));
    assert!(!selftest::math_fma(), "set_math_fma(false) did not select the baseline build");
    let mut checked = 0;
    for (i, &x) in xs.iter().enumerate() {
        let plain = f(x).to_bits();
        assert_eq!(fused[i], plain, "x = {x:e} ({:#x}): FMA build {:#x}, baseline {plain:#x}", x.to_bits(), fused[i]);
        if i % 64 == 0 {
            assert_eq!(plain, exact(x).to_bits(), "x = {x:e}: not the correctly rounded result");
            checked += 1;
        }
    }
    checked
}

// s10_3_c_0, s10_0_g_0: every build of exp/log computes the same, correctly rounded result.
#[test]
fn exp_and_log_fma_build_matches_baseline_bit_for_bit() {
    // exp, log and exp10 (each export with an FMA build).
    if !selftest::set_math_fma(true) {
        eprintln!("SKIP: this CPU (or its OS) has no FMA; only the baseline build exists here");
        return;
    }
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    // exp: uniform over the fast domain, plus small magnitudes down to 2^-62 (both sides of TINY).
    let mut xs: Vec<f64> = (0..200_000).map(|_| (next(&mut s) >> 11) as f64 * 2f64.powi(-53) * 1420.0 - 710.0).collect();
    xs.extend((0..50_000).map(|_| {
        let b = next(&mut s);
        let mag = 2f64.powi(-((b % 62) as i32)) * (1.0 + (b >> 12) as f64 * 2f64.powi(-52));
        if b & 1 == 0 { mag } else { -mag }
    }));
    let n = both(m::exp, |x| Real::exp(x, Rounding::Nearest).0, &xs);
    // log: random positive bit patterns (every binade, subnormals included) and values near 1.
    let mut ls: Vec<f64> = (0..200_000).map(|_| f64::from_bits(next(&mut s) >> 1)).filter(|x| x.is_finite()).collect();
    ls.extend((0..50_000).map(|_| 1.0 + ((next(&mut s) >> 11) as f64 * 2f64.powi(-53) - 0.5) * 2f64.powi(-((next(&mut s) % 60) as i32))));
    let k = both(m::log, |x| Real::log(x, Rounding::Nearest).0, &ls);
    // exp10: uniform over the fast domain, next to the multiples of
    // log10(2)/64 (tiny reduced arguments) and small magnitudes.
    let l = core::f64::consts::LOG10_2 / 64.0;
    let mut ts: Vec<f64> = (0..200_000).map(|_| (next(&mut s) >> 11) as f64 * 2f64.powi(-53) * 616.0 - 308.0).collect();
    ts.extend((0..50_000).map(|_| {
        let b = next(&mut s);
        let c = ((b % 130_000) as f64 - 65_000.0) * l;
        f64::from_bits(c.to_bits().wrapping_add((b >> 40) % 64).wrapping_sub(32))
    }).filter(|x| x.is_finite()));
    ts.extend((0..20_000).map(|_| 2f64.powi(-((next(&mut s) % 62) as i32)) * if next(&mut s) & 1 == 0 { 1.0 } else { -1.0 }));
    let j = both(m::exp10, |x| Real::exp10(x, Rounding::Nearest).0, &ts);
    assert!(n > 3000 && k > 3000 && j > 3000, "sample too small: {n} {k} {j}");
    // Leave the startup decision in force for any later test in this binary.
    assert!(selftest::set_math_fma(true));
}

/// [`both`] for pow's two arguments.
fn both2(xs: &[(f64, f64)]) -> usize {
    assert!(selftest::set_math_fma(true));
    let fused: Vec<u64> = xs.iter().map(|&(x, y)| m::pow(x, y).to_bits()).collect();
    assert!(selftest::set_math_fma(false));
    let mut checked = 0;
    for (i, &(x, y)) in xs.iter().enumerate() {
        let plain = m::pow(x, y).to_bits();
        assert_eq!(fused[i], plain, "pow({x:e}, {y:e}): FMA build {:#x}, baseline {plain:#x}", fused[i]);
        if i % 64 == 0 {
            assert_eq!(plain, Real::pow(x, y, Rounding::Nearest).0.to_bits(), "pow({x:e}, {y:e}): not the correctly rounded result");
            checked += 1;
        }
    }
    checked
}

// s10_3_c_0, s10_0_g_0: exp2, log2, log10 and pow (each export with an
// FMA build) compute the same, correctly rounded result in both builds.
#[test]
fn exp2_logb_pow_fma_build_matches_baseline_bit_for_bit() {
    if !selftest::set_math_fma(true) {
        eprintln!("SKIP: this CPU (or its OS) has no FMA; only the baseline build exists here");
        return;
    }
    let mut s = 0x6a09_e667_f3bc_c908u64;
    let unit = |s: &mut u64| (next(s) >> 11) as f64 * 2f64.powi(-53);
    // exp2: uniform over the fast domain, next to the multiples of 1/64 (r tiny, r = 0), small
    // magnitudes down to 2^-62.
    let mut es: Vec<f64> = (0..150_000).map(|_| unit(&mut s) * 2044.0 - 1022.0).collect();
    es.extend((0..50_000).map(|_| {
        let b = next(&mut s);
        let c = ((b % 130_000) as f64 - 65_000.0) / 64.0;
        f64::from_bits(c.to_bits().wrapping_add((b >> 40) % 64).wrapping_sub(32))
    }).filter(|x| x.is_finite()));
    es.extend((0..20_000).map(|_| 2f64.powi(-((next(&mut s) % 62) as i32)) * (1.0 + unit(&mut s)) * if next(&mut s) & 1 == 0 { 1.0 } else { -1.0 }));
    for bits in [
        0x3fe1_a05c_286d_dfd5u64,
        0x3fe1_a015_1d89_eed7,
        0x3fe1_dfef_124b_101a,
        0xbfdc_bf56_f13d_b4d4,
    ] {
        let x = f64::from_bits(bits);
        let want = Real::exp2(x, Rounding::Nearest).0.to_bits();
        for fma in [true, false] {
            assert!(selftest::set_math_fma(fma));
            assert_eq!(m::exp2(x).to_bits(), want, "exp2({bits:#x}) fma={fma}");
        }
    }
    let a = both(m::exp2, |x| Real::exp2(x, Rounding::Nearest).0, &es);
    // log2, log10: random positive bit patterns (every binade, subnormals included), values near
    // 1 and next to the powers of two and ten.
    let mut ls: Vec<f64> = (0..150_000).map(|_| f64::from_bits(next(&mut s) >> 1)).filter(|x| x.is_finite()).collect();
    ls.extend((0..50_000).map(|_| 1.0 + (unit(&mut s) - 0.5) * 2f64.powi(-((next(&mut s) % 60) as i32))));
    ls.extend((0..20_000).map(|_| {
        let b = next(&mut s);
        let p = if b & 1 == 0 { 2f64.powi((b % 2000) as i32 - 1000) } else { 10f64.powi((b % 600) as i32 - 300) };
        f64::from_bits(p.to_bits().wrapping_add((b >> 40) % 16).wrapping_sub(8))
    }).filter(|x| x.is_finite() && *x > 0.0));
    let b = both(m::log2, |x| Real::log2(x, Rounding::Nearest).0, &ls);
    let c = both(m::log10, |x| Real::log10(x, Rounding::Nearest).0, &ls);
    // pow: the bench ranges, wide x with y·ln x over the exp range, x near 1, negative x with an
    // odd integral y.
    let mut ps: Vec<(f64, f64)> = (0..100_000).map(|_| (0.01 + 9.99 * unit(&mut s), unit(&mut s) * 20.0 - 10.0)).collect();
    ps.extend((0..40_000).map(|_| {
        let x = f64::from_bits(0x0010_0000_0000_0000 + next(&mut s) % 0x7fd0_0000_0000_0000);
        (x, (unit(&mut s) * 1440.0 - 740.0) / x.ln())
    }));
    ps.extend((0..20_000).map(|_| (1.0 + (unit(&mut s) - 0.5) * 2f64.powi(-((next(&mut s) % 50) as i32)), unit(&mut s) * 2000.0 - 1000.0)));
    ps.extend((0..10_000).map(|_| (-(0.5 + unit(&mut s)), f64::from(2 * (next(&mut s) % 300) as i32 - 299))));
    let d = both2(&ps);
    assert!(a > 3000 && b > 3000 && c > 3000 && d > 2000, "sample too small: {a} {b} {c} {d}");
    // pow's refusals (its domain ladder: x positive, normal, finite, not 1; |y| >= 2^-200; y·2^11
    // not an integer): each reaches the accurate path in both builds.
    let (inf, nan, tiny) = (f64::INFINITY, f64::NAN, f64::MIN_POSITIVE / 4.0);
    let edge = [(-2.0, 0.3), (-0.5, 1.5), (-3.0, 3.0), (0.0, 0.7), (-0.0, -0.7), (inf, -0.3), (-inf, 0.3), (nan, 0.3), (2.0, nan), (1.0, 0.3), (tiny, 0.3), (3.0, 2.0), (16.0, 0.25), (2.0, 1e-300), (0.5, 1.0 / 2048.0)];
    for fma in [true, false] {
        assert!(selftest::set_math_fma(fma));
        for (x, y) in edge {
            let (got, want) = (m::pow(x, y), Real::pow(x, y, Rounding::Nearest).0);
            assert_eq!(got.to_bits(), want.to_bits(), "pow({x:e}, {y:e}) refusal, FMA build {fma}: {got:e}, accurate path {want:e}");
        }
    }
    assert!(selftest::set_math_fma(true));
}

/// `sincos` through its export, as one value pair of bits.
fn sincos_bits(x: f64) -> (u64, u64) {
    let (mut s, mut c) = (0.0, 0.0);
    m::sincos(x, core::ptr::from_mut(&mut s), core::ptr::from_mut(&mut c));
    (s.to_bits(), c.to_bits())
}

/// The trig sample: every binade of the fast domain [2^-30, 2^20) and beyond
/// it on both sides, next to the cell edges k·π/64 ± π/128 and the multiples of π/2 (a few ulps
/// apart: reduced arguments near zero and cancellations), and both signs.
fn trig_sample(s: &mut u64) -> Vec<f64> {
    let sign = |b: u64, v: f64| if b & 1 == 0 { v } else { -v };
    let mut xs: Vec<f64> = (0..120_000).map(|_| {
        let b = next(s);
        let e = (b % 60) as i32 - 36; // 2^-36 .. 2^23
        sign(b >> 63, 2f64.powi(e) * (1.0 + (next(s) >> 12) as f64 * 2f64.powi(-52)))
    }).collect();
    let q = core::f64::consts::PI / 128.0;
    xs.extend((0..60_000).map(|_| {
        let b = next(s);
        let k = ((b % 4_000_000) + 1) as f64; // cell edges (odd k) and cell centres (k = 2j) up to ~10^5
        let c = k * q;
        sign(b >> 63, f64::from_bits(c.to_bits().wrapping_add((b >> 40) % 9).wrapping_sub(4)))
    }));
    xs.extend((0..20_000).map(|_| {
        let b = next(s);
        let c = ((b % 600_000) + 1) as f64 * core::f64::consts::FRAC_PI_2;
        sign(b >> 63, f64::from_bits(c.to_bits().wrapping_add((b >> 40) % 5).wrapping_sub(2)))
    }));
    xs
}

// s10_3_c_0, s10_0_g_0: sin, cos, tan and sincos (each export with an FMA
// build) compute the same, correctly rounded result in both builds.
#[test]
fn trig_fma_build_matches_baseline_bit_for_bit() {
    if !selftest::set_math_fma(true) {
        eprintln!("SKIP: this CPU (or its OS) has no FMA; only the baseline build exists here");
        return;
    }
    let mut s = 0xbb67_ae85_84ca_a73bu64;
    let xs = trig_sample(&mut s);
    let a = both(m::sin, |x| Real::sin(x, Rounding::Nearest).0, &xs);
    let b = both(m::cos, |x| Real::cos(x, Rounding::Nearest).0, &xs);
    let c = both(m::tan, |x| Real::tan(x, Rounding::Nearest).0, &xs);
    assert!(a > 3000 && b > 3000 && c > 3000, "sample too small: {a} {b} {c}");
    let fused: Vec<(u64, u64)> = xs.iter().map(|&x| sincos_bits(x)).collect();
    assert!(selftest::set_math_fma(false));
    for (i, &x) in xs.iter().enumerate() {
        let plain = sincos_bits(x);
        assert_eq!(fused[i], plain, "sincos({x:e}): FMA build {:x?}, baseline {plain:x?}", fused[i]);
        if i % 64 == 0 {
            let ((sv, cv), _) = Real::sincos(x, Rounding::Nearest);
            assert_eq!(plain, (sv.to_bits(), cv.to_bits()), "sincos({x:e}): not the correctly rounded pair");
        }
    }
    assert!(selftest::set_math_fma(true));
}

// s10_3_c_0 (D-10.13), s10_0_g_0: erf and erfc (in-place fast paths) give
// the same correctly rounded result in both builds, and in the default environment raise inexact
// alone (and underflow for a subnormal result), as the accurate path does.
#[test]
fn erf_and_erfc_fma_build_matches_baseline_and_raises_inexact_alone() {
    use niji_boundary::posix::s10_math::{feclearexcept, fetestexcept};
    const FE_ALL: i32 = 0x3d;
    const FE_UNDERFLOW: i32 = 0x10;
    const FE_INEXACT: i32 = 0x20;
    if !selftest::set_math_fma(true) {
        eprintln!("SKIP: this CPU (or its OS) has no FMA; only the baseline build exists here");
        return;
    }
    let mut s = 0x6a09_e667_f3bc_c908u64;
    let unit = |s: &mut u64| (next(s) >> 11) as f64 * 2f64.powi(-53);
    // (−7, 7): every branch of both functions; [1, 27.6): erfc's e^(−x²)·Y branch and its end,
    // subnormal results included; magnitudes down to 2^-60 on both sides of 2^-55.
    let mut xs: Vec<f64> = (0..100_000).map(|_| unit(&mut s) * 14.0 - 7.0).collect();
    xs.extend((0..50_000).map(|_| 1.0 + unit(&mut s) * 26.6));
    xs.extend((0..20_000).map(|_| {
        let b = next(&mut s);
        let mag = 2f64.powi(-((b % 60) as i32)) * (1.0 + (b >> 12) as f64 * 2f64.powi(-52));
        if b & 1 == 0 { mag } else { -mag }
    }));
    let n = both(m::erf, |x| niji_math::special::erf(x, Rounding::Nearest).0, &xs);
    let k = both(m::erfc, |x| niji_math::special::erfc(x, Rounding::Nearest).0, &xs);
    assert!(n > 2000 && k > 2000, "sample too small: {n} {k}");
    for build in [true, false] {
        assert!(selftest::set_math_fma(build));
        for &x in xs.iter().step_by(7) {
            for (name, f) in [("erf", m::erf as extern "C" fn(f64) -> f64), ("erfc", m::erfc)] {
                feclearexcept(FE_ALL);
                let v = f(x);
                let raised = fetestexcept(FE_ALL);
                // Every sampled x is finite and nonzero, so every result is inexact; below 2^-1022
                // (zero included: erfc x for x above about 27.2) it is tiny, so underflow too.
                let want = FE_INEXACT | if v.abs() < f64::MIN_POSITIVE { FE_UNDERFLOW } else { 0 };
                assert_eq!(raised, want, "{name}({x:e}) = {v:e} (FMA build {build}): flags {raised:#x}, expected {want:#x}");
            }
        }
    }
    assert!(selftest::set_math_fma(true));
}

// s10_3_c_0 (D-10.13), s10_0_g_0: erf for |x| < 2^-55 (c·x rounded by one FMA
// or by integer arithmetic, tools/proofs/erf_tiny_f64.py) in both builds and all four modes against
// the 384-bit path: every binade of the band with random significands, each binade's ends, the
// significands either side of 2^53/c (the integer path's switch) and the proof's hard significand
// at every exponent, the subnormal edges and M0. Flags: inexact always; underflow exactly when the
// result is below 2^-1022, or for M0 in round-to-nearest (its result 2^-1022 is tiny rounded to 53
// bits; a black-box probe of the reference raises underflow there too).
#[test]
fn erf_tiny_band_rounds_correctly_with_its_flags_in_every_mode() {
    use niji_boundary::posix::s10_math::{feclearexcept, fesetround, fetestexcept};
    const FE_ALL: i32 = 0x3d;
    const FE_UNDERFLOW: i32 = 0x10;
    const FE_INEXACT: i32 = 0x20;
    const MODES: [(i32, Rounding); 4] =
        [(0, Rounding::Nearest), (0x800, Rounding::Up), (0x400, Rounding::Down), (0xc00, Rounding::Zero)];
    const MANT: u64 = 0x000f_ffff_ffff_ffff;
    const M0: u64 = 0x000e_2dfc_48da_77b5;
    const HARD: u64 = 0x0018_430f_efa1_5cea;
    const T: u64 = 0x001c_5bf8_91b4_ef6b;
    let mut s = 0x243f_6a88_85a3_08d3u64;
    let mut xs: Vec<f64> = Vec::new();
    for e in 1..=967u64 {
        xs.extend((0..16).map(|_| f64::from_bits(e << 52 | next(&mut s) >> 12)));
        for m in [0, MANT, HARD & MANT, (T - 1) & MANT, T & MANT] {
            xs.push(f64::from_bits(e << 52 | m));
        }
    }
    for m in [1, 2, 3, 0x7f, M0 - 1, M0, M0 + 1, 1 << 51, (1 << 52) - 2, (1 << 52) - 1] {
        xs.push(f64::from_bits(m));
    }
    xs.extend((0..3000).map(|_| f64::from_bits(1 + next(&mut s) % MANT)));
    let neg: Vec<f64> = xs.iter().map(|x| -x).collect();
    xs.extend(neg);
    let want: Vec<[f64; 4]> =
        xs.iter().map(|&x| MODES.map(|(_, r)| niji_math::special::erf_accurate::<f64>(x, r).0)).collect();
    let mut builds = 0;
    for fma in [true, false] {
        if !selftest::set_math_fma(fma) {
            eprintln!("SKIP FMA build: this CPU (or its OS) has no FMA");
            continue;
        }
        builds += 1;
        for (k, (round, mode)) in MODES.into_iter().enumerate() {
            let mut got = Vec::with_capacity(xs.len());
            assert_eq!(fesetround(round), 0);
            for &x in &xs {
                feclearexcept(FE_ALL);
                let v = m::erf(x);
                got.push((v, fetestexcept(FE_ALL)));
            }
            assert_eq!(fesetround(0), 0);
            for (i, &x) in xs.iter().enumerate() {
                let (v, raised) = got[i];
                assert_eq!(v.to_bits(), want[i][k].to_bits(), "erf({x:e}) in {mode:?} (FMA build {fma}): {v:e}, 384-bit path {:e}", want[i][k]);
                let tiny = v.abs() < f64::MIN_POSITIVE || (k == 0 && x.abs().to_bits() == M0);
                let flags = FE_INEXACT | if tiny { FE_UNDERFLOW } else { 0 };
                assert_eq!(raised, flags, "erf({x:e}) = {v:e} in {mode:?} (FMA build {fma}): flags {raised:#x}, expected {flags:#x}");
            }
        }
    }
    assert!(selftest::set_math_fma(true) || builds == 1);
    // ±0 returns itself with no flag.
    for z in [0.0f64, -0.0] {
        feclearexcept(FE_ALL);
        assert_eq!(m::erf(z).to_bits(), z.to_bits());
        assert_eq!(fetestexcept(FE_ALL), 0, "erf({z:e}) raised a flag");
    }
}

/// `count` signed values `±m·2^-e` (`e` below `emax`) scaled by `scale`, and `count` uniform in
/// `[lo, hi)`.
fn sample(s: &mut u64, count: usize, emax: u64, scale: f64, lo: f64, hi: f64) -> Vec<f64> {
    let mut xs: Vec<f64> = (0..count)
        .map(|_| {
            let b = next(s);
            let mag = scale * 2f64.powi(-((b % emax) as i32)) * (1.0 + (b >> 12) as f64 * 2f64.powi(-52));
            if b & 1 == 0 { mag } else { -mag }
        })
        .collect();
    xs.extend((0..count).map(|_| lo + (next(s) >> 11) as f64 * 2f64.powi(-53) * (hi - lo)));
    xs
}

// s10_0_f_0, s10_0_g_0: every build of expm1/log1p/sinh/cosh/tanh/cbrt computes the same,
// correctly rounded result.
#[test]
fn expm1_log1p_hyperbolic_cbrt_fma_build_matches_baseline_bit_for_bit() {
    if !selftest::set_math_fma(true) {
        eprintln!("SKIP: this CPU (or its OS) has no FMA; only the baseline build exists here");
        return;
    }
    let mut s = 0x2545_f491_4f6c_dd1du64;
    let ex = sample(&mut s, 60_000, 62, 0.03, -38.0, 710.0);
    let a = both(m::expm1, |x| Real::expm1(x, Rounding::Nearest).0, &ex);
    let lp: Vec<f64> = sample(&mut s, 60_000, 62, 0.01, -1.0, 8.0).into_iter().chain((0..20_000).map(|_| f64::from_bits(next(&mut s) >> 1))).filter(|x| x.is_finite()).collect();
    let b = both(m::log1p, |x| Real::log1p(x, Rounding::Nearest).0, &lp);
    let hy = sample(&mut s, 60_000, 62, 0.03, -712.0, 712.0);
    let c = both(m::sinh, |x| Real::sinh(x, Rounding::Nearest).0, &hy);
    let d = both(m::cosh, |x| Real::cosh(x, Rounding::Nearest).0, &hy);
    let th = sample(&mut s, 60_000, 62, 0.03, -23.0, 23.0);
    let e = both(m::tanh, |x| Real::tanh(x, Rounding::Nearest).0, &th);
    let cb: Vec<f64> = (0..120_000).map(|_| f64::from_bits(next(&mut s))).filter(|x| x.is_finite()).chain((1..3000).map(|n| f64::from(n).powi(3))).collect();
    let f = both(m::cbrt, |x| Real::cbrt(x, Rounding::Nearest).0, &cb);
    assert!([a, b, c, d, e, f].iter().all(|&n| n > 1000), "sample too small: {a} {b} {c} {d} {e} {f}");
    assert!(selftest::set_math_fma(true));
}

/// `cexp` through its export, as one pair of bits.
fn cexp_bits((x, y): (f64, f64)) -> (u64, u64) {
    let r = m::cexp(niji_boundary::mathret::Complex { re: x, im: y });
    (r.re.to_bits(), r.im.to_bits())
}

// s10_0_f_0, s10_0_g_0: cexp's in-place quick tier (D-10.53) gives the same
// pair in both builds, and that pair is the 384-bit route's (correctly rounded) one. Regimes:
// general, y next to π/2 + kπ (cos y tiny, the bound stays relative), x near the overflow and
// underflow thresholds (the scaling's range checks), and |y| up to 2^20 (the reduction's range).
#[test]
fn cexp_fma_build_matches_baseline_bit_for_bit() {
    if !selftest::set_math_fma(true) {
        eprintln!("SKIP: this CPU (or its OS) has no FMA; only the baseline build exists here");
        return;
    }
    let mut s = 0x6a09_e667_f3bc_c908u64;
    let mut u = |lo: f64, hi: f64| lo + (next(&mut s) >> 11) as f64 * 2f64.powi(-53) * (hi - lo);
    let zs: Vec<(f64, f64)> = (0..24_000)
        .map(|i| match i % 5 {
            0 => (u(-30.0, 30.0), u(-12.0, 12.0)),
            1 => (u(-5.0, 5.0), (u(-64.0, 64.0).round() + 0.5) * core::f64::consts::PI + u(-1e-9, 1e-9)),
            2 => (u(700.0, 746.0), u(-4.0, 4.0)),
            3 => (u(-746.0, -700.0), u(-4.0, 4.0)),
            _ => (u(-2.0, 2.0), u(-1.1e6, 1.1e6)),
        })
        .collect();
    let fused: Vec<(u64, u64)> = zs.iter().map(|&z| cexp_bits(z)).collect();
    assert!(selftest::set_math_fma(false));
    for (i, &z) in zs.iter().enumerate() {
        let plain = cexp_bits(z);
        assert_eq!(fused[i], plain, "cexp({z:?}): FMA build {:x?}, baseline {plain:x?}", fused[i]);
        if i % 16 == 0 {
            let ((re, im), _) = niji_math::complex::cexp_route(z.0, z.1, Rounding::Nearest);
            assert_eq!(plain, (re.to_bits(), im.to_bits()), "cexp({z:?}): not the 384-bit route's pair");
        }
    }
    assert!(selftest::set_math_fma(true));
}


// s10_0_f_0, s10_3_c_0: hypotf (inline MXCSR + sqrtsd fast path) and powf (direct base-2
// one-pass kernel) match niji-math's accurate paths bit for bit in all four rounding modes,
// and exact Pythagorean hypotf triples raise no FE_INEXACT.
#[test]
fn hypotf_and_powf_fast_paths_match_accurate_in_all_modes() {
    use niji_boundary::posix::s10_math::{feclearexcept, fesetround, fetestexcept};
    const FE_ALL: i32 = 0x3d;
    const FE_INEXACT: i32 = 0x20;
    const MODES: [(i32, Rounding); 4] = [
        (0x000, Rounding::Nearest),
        (0x400, Rounding::Down),
        (0x800, Rounding::Up),
        (0xc00, Rounding::Zero),
    ];
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    let mut hpairs: Vec<(f32, f32)> = vec![
        (3.0, 4.0),
        (5.0, 12.0),
        (8.0, 15.0),
        (20.0, 21.0),
        (0.0, 0.0),
        (-0.0, 3.5),
        (f32::MIN_POSITIVE, f32::MIN_POSITIVE),
        (f32::from_bits(1), 1.0),
        (f32::from_bits(1), f32::from_bits(1)),
        (f32::MAX, f32::MAX),
        (f32::MAX, 1.0),
        (f32::INFINITY, f32::NAN),
        (f32::NAN, 1.0),
        (1.0, 2f32.powi(-12)),
        (1.0, 2f32.powi(-25)),
    ];
    for _ in 0..4_000 {
        let a = f32::from_bits((next(&mut s) as u32) & 0x7eff_ffff);
        let b = f32::from_bits((next(&mut s) as u32) & 0x7eff_ffff);
        let sa = if next(&mut s) & 1 == 0 { a } else { -a };
        let sb = if next(&mut s) & 1 == 0 { b } else { -b };
        hpairs.push((sa, sb));
    }
    for (rc, mode) in MODES {
        let wants: Vec<f32> = hpairs.iter().map(|&(a, b)| niji_math::pow::hypot(a, b, mode).0).collect();
        assert_eq!(fesetround(rc), 0);
        let gots: Vec<f32> = hpairs.iter().map(|&(a, b)| m::hypotf(a, b)).collect();
        assert_eq!(fesetround(0), 0);
        for ((&(a, b), got), want) in hpairs.iter().zip(gots).zip(wants) {
            if want.is_nan() {
                assert!(got.is_nan(), "hypotf({a:e}, {b:e}) {mode:?} not NaN");
            } else {
                assert_eq!(got.to_bits(), want.to_bits(), "hypotf({a:e}, {b:e}) {mode:?}: {got:e}, want {want:e}");
            }
        }
    }
    for (a, b, c) in [(3.0f32, 4.0f32, 5.0f32), (5.0, 12.0, 13.0), (8.0, 15.0, 17.0), (20.0, 21.0, 29.0)] {
        feclearexcept(FE_ALL);
        let v = m::hypotf(a, b);
        let flags = fetestexcept(FE_ALL);
        assert_eq!(v.to_bits(), c.to_bits(), "hypotf({a}, {b}) exact");
        assert_eq!(flags, 0, "hypotf({a}, {b}) raised flags {flags:#x}");
    }
    feclearexcept(FE_ALL);
    let _ = m::hypotf(1.0, 2.0);
    assert_eq!(fetestexcept(FE_ALL), FE_INEXACT, "hypotf(1, 2) must raise FE_INEXACT alone");

    // powf: dense box, special y (0, ±0, 1, 2, k/8 for 0 < y < 16), negative x, powers of two, edges.
    let mut ppairs: Vec<(f32, f32)> = vec![
        (1.5, 0.0),
        (1.5, -0.0),
        (f32::INFINITY, 0.0),
        (f32::NAN, 0.0),
        (1.5, 1.0),
        (-2.5, 1.0),
        (1.5, 2.0),
        (-3.25, 2.0),
        (2f32.powi(-70), 2.0),
        (2f32.powi(70), 2.0),
        (-2.5, 3.0),
        (-2.5, 4.0),
        (-2.5, 2.5),
        (-2.5, 0.5),
        (2.0, 0.5),
        (4.0, 0.5),
        (8.0, 1.0 / 3.0),
        (9.0, 1.5),
        (1.0 + f32::EPSILON, 1e6),
        (f32::from_bits(1), 0.5),
        (1.5, f32::from_bits(1)),
        (1.5, f32::INFINITY),
        (1.5, f32::NEG_INFINITY),
        (1.5, f32::NAN),
    ];
    for k in 1..=128u32 {
        let y = (k as f32) * 0.125;
        ppairs.push((1.375, y));
        ppairs.push((1.375, f32::from_bits(y.to_bits().wrapping_add(1))));
        ppairs.push((1.375, f32::from_bits(y.to_bits().wrapping_sub(1))));
    }
    for _ in 0..4_000 {
        let x = 0.01f32 + 9.99f32 * ((next(&mut s) >> 40) as f32 * 2f32.powi(-24));
        let y = -10.0f32 + 20.0f32 * ((next(&mut s) >> 40) as f32 * 2f32.powi(-24));
        ppairs.push((x, y));
    }
    for (rc, mode) in MODES {
        let wants: Vec<f32> = ppairs.iter().map(|&(x, y)| niji_math::pow::pow(x, y, mode).0).collect();
        assert_eq!(fesetround(rc), 0);
        let gots: Vec<f32> = ppairs.iter().map(|&(x, y)| m::powf(x, y)).collect();
        assert_eq!(fesetround(0), 0);
        for ((&(x, y), got), want) in ppairs.iter().zip(gots).zip(wants) {
            if want.is_nan() {
                assert!(got.is_nan(), "powf({x:e}, {y:e}) {mode:?} not NaN");
            } else {
                assert_eq!(got.to_bits(), want.to_bits(), "powf({x:e}, {y:e}) {mode:?}: {got:e}, want {want:e}");
            }
        }
    }
}

// s10_5_c_0, s10_0_f_0: cpow in-place entry matches cpow_route bit for bit in SSE2 and FMA
// builds across cbench_libm operands, exact cases, and directed modes, raising FE_INEXACT alone
// on interior points and zero flags on exact results.
#[test]
fn cpow_in_place_matches_route_and_flags_in_both_builds() {
    use niji_boundary::mathret::Complex;
    use niji_boundary::posix::s10_math::{feclearexcept, fesetround, fetestexcept};
    const FE_ALL: i32 = 0x3d;
    const FE_INEXACT: i32 = 0x20;
    let z = |re: f64, im: f64| Complex { re, im };
    let w = z(1.5, 0.25);
    let mut r = 88_172_645_463_325_252u64;
    let mut pts = Vec::with_capacity(256);
    for _ in 0..256 {
        let mut u = || {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            let frac = (f64::from_bits(0x3ff0_0000_0000_0000 | (r >> 12)) - 1.0)
                + if (r >> 11) & 1 != 0 { f64::from_bits(0x3ca0_0000_0000_0000) } else { 0.0 };
            -3.0 + 6.0 * frac
        };
        pts.push((u(), u()));
    }
    let has_fma = selftest::set_math_fma(true);
    let builds: &[bool] = if has_fma { &[false, true] } else { &[false] };
    for &fma in builds {
        selftest::set_math_fma(fma);
        for &(x, y) in &pts {
            let want = niji_math::complex::cpow_route(x, y, w.re, w.im, Rounding::Nearest).0;
            feclearexcept(FE_ALL);
            let got = m::cpow(z(x, y), w);
            let flags = fetestexcept(FE_ALL);
            assert_eq!((got.re.to_bits(), got.im.to_bits()), (want.0.to_bits(), want.1.to_bits()), "cpow({x:e}, {y:e}) fma={fma}");
            assert_eq!(flags, FE_INEXACT, "cpow({x:e}, {y:e}) fma={fma} flags={flags:#x}");
        }
        // Exact integer and half-power cases must decline the in-place tier and raise zero flags.
        for ((xr, xi), (wr, wi), (er, ei)) in [
            ((1.0, 1.0), (2.0, 0.0), (0.0f64, 2.0f64)),
            ((3.0, 4.0), (0.5, 0.0), (2.0, 1.0)),
            ((3.0, 4.0), (2.0, 0.0), (-7.0, 24.0)),
        ] {
            feclearexcept(FE_ALL);
            let got = m::cpow(z(xr, xi), z(wr, wi));
            let flags = fetestexcept(FE_ALL);
            assert_eq!((got.re.to_bits(), got.im.to_bits()), (er.to_bits(), ei.to_bits()), "cpow exact fma={fma}");
            assert_eq!(flags, 0, "cpow exact fma={fma} raised flags {flags:#x}");
        }
        // Directed rounding falls through to the envelope and matches cpow_route.
        for (rc, mode) in [(0x400, Rounding::Down), (0x800, Rounding::Up), (0xc00, Rounding::Zero)] {
            assert_eq!(fesetround(rc), 0);
            let got = m::cpow(z(1.75, -0.625), w);
            assert_eq!(fesetround(0), 0);
            let want = niji_math::complex::cpow_route(1.75, -0.625, w.re, w.im, mode).0;
            assert_eq!((got.re.to_bits(), got.im.to_bits()), (want.0.to_bits(), want.1.to_bits()), "cpow {mode:?} fma={fma}");
        }
    }
    if has_fma {
        assert!(selftest::set_math_fma(true));
    }
}

// s10_5_c_0, s10_0_f_0: extreme aspect ratios inside csqrt_parts's [2^-400, 2^400) window
// return the exact csqrt_route result with zero FE_UNDERFLOW in both SSE2 and FMA builds.
#[test]
fn csqrt_extreme_aspect_ratio_raises_no_underflow() {
    use niji_boundary::mathret::Complex;
    use niji_boundary::posix::s10_math::{feclearexcept, fetestexcept};
    const FE_ALL: i32 = 0x3d;
    const FE_UNDERFLOW: i32 = 0x10;
    const FE_INEXACT: i32 = 0x20;
    let cases = [
        (2.0f64.powi(399), 2.0f64.powi(-400)),
        (-2.0f64.powi(399), 2.0f64.powi(-400)),
        (2.0f64.powi(399), -2.0f64.powi(-400)),
        (-2.0f64.powi(399), -2.0f64.powi(-400)),
        (2.0f64.powi(-400), 2.0f64.powi(399)),
        (-2.0f64.powi(-400), 2.0f64.powi(399)),
        (2.0f64.powi(-400), -2.0f64.powi(399)),
        (2.0f64.powi(-400), 2.0f64.powi(398)),
        (-2.0f64.powi(-400), 2.0f64.powi(398)),
        (2.0f64.powi(398), 2.0f64.powi(-100)),
        (1.0, 2.0f64.powi(-350)),
    ];
    let has_fma = selftest::set_math_fma(true);
    let builds: &[bool] = if has_fma { &[false, true] } else { &[false] };
    for &fma in builds {
        selftest::set_math_fma(fma);
        for (x, y) in cases {
            let (want, _) = niji_math::complex::csqrt_route(x, y, Rounding::Nearest);
            feclearexcept(FE_ALL);
            let got = m::csqrt(Complex { re: x, im: y });
            let flags = fetestexcept(FE_ALL);
            assert_eq!(
                (got.re.to_bits(), got.im.to_bits()),
                (want.0.to_bits(), want.1.to_bits()),
                "csqrt({x:e}, {y:e}) fma={fma}"
            );
            assert_eq!(
                flags & FE_UNDERFLOW,
                0,
                "csqrt({x:e}, {y:e}) fma={fma} leaked FE_UNDERFLOW (flags={flags:#x})"
            );
            assert_eq!(flags, FE_INEXACT, "csqrt({x:e}, {y:e}) fma={fma} flags={flags:#x}");
        }
    }
    if has_fma {
        assert!(selftest::set_math_fma(true));
    }
}

// s10_0_f_0, s10_0_g_0, s10_3_c_0: leaf FMA tail-call envelopes across all dispatched elementary
// functions preserve exact IEEE rounding in every direction, exact/inexact/domain/range flags and
// errno, huge-arg Payne-Hanek and powf edge fallbacks, and fresh MXCSR reads across calls.
#[test]
fn leaf_fma_envelopes_honor_rounding_flags_errno_and_fallbacks() {
    use niji_boundary::posix::s10_math::{feclearexcept, fesetround, fetestexcept};
    const FE_ALL: i32 = 0x3d;
    const FE_INVALID: i32 = 0x01;
    const FE_OVERFLOW: i32 = 0x08;
    const FE_INEXACT: i32 = 0x20;
    const EDOM: i32 = 33;
    const ERANGE: i32 = 34;
    const MODES: [(i32, Rounding); 4] = [
        (0x000, Rounding::Nearest),
        (0x400, Rounding::Down),
        (0x800, Rounding::Up),
        (0xc00, Rounding::Zero),
    ];

    let has_fma = selftest::set_math_fma(true);
    let builds: &[bool] = if has_fma { &[false, true] } else { &[false] };
    let trig_xs = [0.75f64, -1.25, 1e7, -1e12, 1e20];
    let trig_fs = [0.75f32, -1.25, 1e6, -1e10];

    for &fma in builds {
        assert!(selftest::set_math_fma(fma));
        for (rc, mode) in MODES {
            // Verify consecutive fesetround switches are always observed by fpregs::mxcsr().
            let x = 0.625f64;
            let y = 1.375f64;
            let w_exp = Real::exp(x, mode).0.to_bits();
            let w_exp2 = Real::exp2(x, mode).0.to_bits();
            let w_exp10 = Real::exp10(x, mode).0.to_bits();
            let w_expm1 = Real::expm1(x, mode).0.to_bits();
            let w_log = Real::log(y, mode).0.to_bits();
            let w_log2 = Real::log2(y, mode).0.to_bits();
            let w_log10 = Real::log10(y, mode).0.to_bits();
            let w_log1p = Real::log1p(x, mode).0.to_bits();
            let w_pow = Real::pow(y, x, mode).0.to_bits();
            let w_cbrt = Real::cbrt(y, mode).0.to_bits();
            let w_sinh = Real::sinh(x, mode).0.to_bits();
            let w_cosh = Real::cosh(x, mode).0.to_bits();
            let w_tanh = Real::tanh(x, mode).0.to_bits();
            let w_asinh = Real::asinh(x, mode).0.to_bits();
            let w_acosh = Real::acosh(y, mode).0.to_bits();
            let w_atanh = Real::atanh(x, mode).0.to_bits();
            let w_erf = niji_math::special::erf(x, mode).0.to_bits();
            let w_erfc = niji_math::special::erfc(x, mode).0.to_bits();
            let w_hypot = niji_math::pow::hypot_exact(x, y, mode).0.to_bits();
            let w_atan2 = Real::atan2(x, y, mode).0.to_bits();

            assert_eq!(fesetround(rc), 0);
            let g_exp = m::exp(x).to_bits();
            let g_exp2 = m::exp2(x).to_bits();
            let g_exp10 = m::exp10(x).to_bits();
            let g_expm1 = m::expm1(x).to_bits();
            let g_log = m::log(y).to_bits();
            let g_log2 = m::log2(y).to_bits();
            let g_log10 = m::log10(y).to_bits();
            let g_log1p = m::log1p(x).to_bits();
            let g_pow = m::pow(y, x).to_bits();
            let g_cbrt = m::cbrt(y).to_bits();
            let g_sinh = m::sinh(x).to_bits();
            let g_cosh = m::cosh(x).to_bits();
            let g_tanh = m::tanh(x).to_bits();
            let g_asinh = m::asinh(x).to_bits();
            let g_acosh = m::acosh(y).to_bits();
            let g_atanh = m::atanh(x).to_bits();
            let g_erf = m::erf(x).to_bits();
            let g_erfc = m::erfc(x).to_bits();
            let g_hypot = m::hypot(x, y).to_bits();
            let g_atan2 = m::atan2(x, y).to_bits();
            assert_eq!(fesetround(0), 0);

            assert_eq!(g_exp, w_exp, "exp {mode:?} fma={fma}");
            assert_eq!(g_exp2, w_exp2, "exp2 {mode:?} fma={fma}");
            assert_eq!(g_exp10, w_exp10, "exp10 {mode:?} fma={fma}");
            assert_eq!(g_expm1, w_expm1, "expm1 {mode:?} fma={fma}");
            assert_eq!(g_log, w_log, "log {mode:?} fma={fma}");
            assert_eq!(g_log2, w_log2, "log2 {mode:?} fma={fma}");
            assert_eq!(g_log10, w_log10, "log10 {mode:?} fma={fma}");
            assert_eq!(g_log1p, w_log1p, "log1p {mode:?} fma={fma}");
            assert_eq!(g_pow, w_pow, "pow {mode:?} fma={fma}");
            assert_eq!(g_cbrt, w_cbrt, "cbrt {mode:?} fma={fma}");
            assert_eq!(g_sinh, w_sinh, "sinh {mode:?} fma={fma}");
            assert_eq!(g_cosh, w_cosh, "cosh {mode:?} fma={fma}");
            assert_eq!(g_tanh, w_tanh, "tanh {mode:?} fma={fma}");
            assert_eq!(g_asinh, w_asinh, "asinh {mode:?} fma={fma}");
            assert_eq!(g_acosh, w_acosh, "acosh {mode:?} fma={fma}");
            assert_eq!(g_atanh, w_atanh, "atanh {mode:?} fma={fma}");
            assert_eq!(g_erf, w_erf, "erf {mode:?} fma={fma}");
            assert_eq!(g_erfc, w_erfc, "erfc {mode:?} fma={fma}");
            assert_eq!(g_hypot, w_hypot, "hypot {mode:?} fma={fma}");
            assert_eq!(g_atan2, w_atan2, "atan2 {mode:?} fma={fma}");

            // Directed reduction edges just above 0.5*ln2/128 where exp(x) sits just below an
            // f64 boundary: verifies the upward rounding direction's half-step offset.
            for bits in [0x3f66_2e42_fefa_3c41u64, 0x3f66_2e42_fefa_3e40, 0x3f66_2e42_fefa_403e] {
                let ex = f64::from_bits(bits);
                let want = Real::exp(ex, mode).0.to_bits();
                assert_eq!(fesetround(rc), 0);
                let got = m::exp(ex).to_bits();
                assert_eq!(fesetround(0), 0);
                assert_eq!(got, want, "exp({bits:#x}) {mode:?} fma={fma}");
            }

            // Trig f64 (including huge Payne-Hanek arguments) and sincos.
            for &tx in &trig_xs {
                let ws = Real::sin(tx, mode).0.to_bits();
                let wc = Real::cos(tx, mode).0.to_bits();
                let wt = Real::tan(tx, mode).0.to_bits();
                let (wsc_s, wsc_c) = Real::sincos(tx, mode).0;
                let (mut gs_out, mut gc_out) = (0.0f64, 0.0f64);
                assert_eq!(fesetround(rc), 0);
                let gs = m::sin(tx).to_bits();
                let gc = m::cos(tx).to_bits();
                let gt = m::tan(tx).to_bits();
                m::sincos(tx, &raw mut gs_out, &raw mut gc_out);
                assert_eq!(fesetround(0), 0);
                assert_eq!(gs, ws, "sin({tx:e}) {mode:?} fma={fma}");
                assert_eq!(gc, wc, "cos({tx:e}) {mode:?} fma={fma}");
                assert_eq!(gt, wt, "tan({tx:e}) {mode:?} fma={fma}");
                assert_eq!(gs_out.to_bits(), wsc_s.to_bits(), "sincos.s({tx:e}) {mode:?} fma={fma}");
                assert_eq!(gc_out.to_bits(), wsc_c.to_bits(), "sincos.c({tx:e}) {mode:?} fma={fma}");
            }

            // Trig f32 (including large Payne-Hanek arguments) and sincosf.
            for &tx in &trig_fs {
                let ws = Real::sin(tx, mode).0.to_bits();
                let wc = Real::cos(tx, mode).0.to_bits();
                let wt = Real::tan(tx, mode).0.to_bits();
                let (wsc_s, wsc_c) = Real::sincos(tx, mode).0;
                let (mut gs_out, mut gc_out) = (0.0f32, 0.0f32);
                assert_eq!(fesetround(rc), 0);
                let gs = m::sinf(tx).to_bits();
                let gc = m::cosf(tx).to_bits();
                let gt = m::tanf(tx).to_bits();
                m::sincosf(tx, &raw mut gs_out, &raw mut gc_out);
                assert_eq!(fesetround(0), 0);
                assert_eq!(gs, ws, "sinf({tx:e}) {mode:?} fma={fma}");
                assert_eq!(gc, wc, "cosf({tx:e}) {mode:?} fma={fma}");
                assert_eq!(gt, wt, "tanf({tx:e}) {mode:?} fma={fma}");
                assert_eq!(gs_out.to_bits(), wsc_s.to_bits(), "sincosf.s({tx:e}) {mode:?} fma={fma}");
                assert_eq!(gc_out.to_bits(), wsc_c.to_bits(), "sincosf.c({tx:e}) {mode:?} fma={fma}");
            }

            // powf: interior leaf + edge miss + full envelope fallback in both FMA and SSE2.
            for &(px, py) in &[(1.75f32, 2.3f32), (1.5, 0.0), (-2.5, 3.0), (2.0, 0.5), (f32::NAN, 1.0)] {
                let wp = Real::pow(px, py, mode).0;
                assert_eq!(fesetround(rc), 0);
                let gp = m::powf(px, py);
                assert_eq!(fesetround(0), 0);
                if wp.is_nan() {
                    assert!(gp.is_nan(), "powf({px}, {py}) {mode:?} fma={fma} not NaN");
                } else {
                    assert_eq!(gp.to_bits(), wp.to_bits(), "powf({px}, {py}) {mode:?} fma={fma}");
                }
            }
        }

        // Exact cases raise zero flags; domain/range errors set flags and errno cleanly.
        for (name, got, want) in [
            ("exp2(3)", { feclearexcept(FE_ALL); m::exp2(3.0) }, 8.0f64),
            ("log2(8)", { feclearexcept(FE_ALL); m::log2(8.0) }, 3.0),
            ("log10(1000)", { feclearexcept(FE_ALL); m::log10(1000.0) }, 3.0),
            ("hypot(3,4)", { feclearexcept(FE_ALL); m::hypot(3.0, 4.0) }, 5.0),
            ("acos(1)", { feclearexcept(FE_ALL); m::acos(1.0) }, 0.0),
        ] {
            assert_eq!(got.to_bits(), want.to_bits(), "{name} fma={fma}");
            assert_eq!(fetestexcept(FE_ALL), 0, "{name} raised flags fma={fma}");
        }

        niji_boundary::errno::set_raw(0);
        feclearexcept(FE_ALL);
        assert!(m::log(-1.0).is_nan());
        assert_eq!(fetestexcept(FE_ALL), FE_INVALID, "log(-1) flags fma={fma}");
        assert_eq!(niji_boundary::errno::get(), EDOM, "log(-1) errno fma={fma}");

        niji_boundary::errno::set_raw(0);
        feclearexcept(FE_ALL);
        assert!(m::acosh(0.5).is_nan());
        assert_eq!(fetestexcept(FE_ALL), FE_INVALID, "acosh(0.5) flags fma={fma}");
        assert_eq!(niji_boundary::errno::get(), EDOM, "acosh(0.5) errno fma={fma}");

        niji_boundary::errno::set_raw(0);
        feclearexcept(FE_ALL);
        assert!(m::exp(1000.0).is_infinite());
        assert_eq!(fetestexcept(FE_ALL), FE_OVERFLOW | FE_INEXACT, "exp(1000) flags fma={fma}");
        assert_eq!(niji_boundary::errno::get(), ERANGE, "exp(1000) errno fma={fma}");
    }
    if has_fma {
        assert!(selftest::set_math_fma(true));
    }
}

// s10_0_f_0, s10_0_g_0, s10_3_c_0 (D-10.13, D-10.25): newly FMA-dispatched and MXCSR-free
// one-pass exports (`expf`, `exp2f`, `exp10f`, `log1pf`, `sincosf`, `erff`, `erfcf`, `lgammaf`,
// `lgamma`) match accurate paths bit for bit in both SSE2 and FMA builds across all four rounding
// modes, update `signgam`/`__signgam` properly, and honor exact/inexact/pole/domain/range flags.
#[test]
fn last_holdouts_fma_and_onepass_match_accurate_flags_and_signgam() {
    use core::sync::atomic::Ordering;
    use niji_boundary::posix::s10_math::{feclearexcept, fesetround, fetestexcept};
    const FE_ALL: i32 = 0x3d;
    const FE_INVALID: i32 = 0x01;
    const FE_DIVBYZERO: i32 = 0x04;
    const FE_INEXACT: i32 = 0x20;
    const EDOM: i32 = 33;
    const ERANGE: i32 = 34;
    const MODES: [(i32, Rounding); 4] = [
        (0x000, Rounding::Nearest),
        (0x400, Rounding::Down),
        (0x800, Rounding::Up),
        (0xc00, Rounding::Zero),
    ];

    let has_fma = selftest::set_math_fma(true);
    let builds: &[bool] = if has_fma { &[false, true] } else { &[false] };
    let f32_exp_xs = [-10.5f32, -0.375, -2f32.powi(-28), 0.0, 2f32.powi(-28), 0.625, 3.0, 10.5, f32::NAN];
    let f32_log1p_xs = [-0.99f32, -0.5, -1.0 / 256.0, -2f32.powi(-27), 0.0, 2f32.powi(-27), 0.375, 5.25, 1e10];
    let f32_erf_xs = [-5.0f32, -4.0, -2.5, -1.25, -0.5, -2f32.powi(-31), 0.0, 0.5, 1.25, 2.5, 4.0, 8.5, 9.5];
    let f32_lg_xs = [-9.75f32, -3.143_825_8, -2.5, -1.5, -0.25, 0.5, 0.95, 1.0, 1.05, 1.95, 2.0, 2.05, 5.5, 40.0];
    let f64_lg_xs = [-9.75f64, -3.5, -2.45, -1.5, -0.25, -0.01, 0.01, 0.5, 0.99, 1.0, 1.01, 1.99, 2.0, 2.01, 5.5, 20.0];

    for &fma in builds {
        assert!(selftest::set_math_fma(fma));
        for (rc, mode) in MODES {
            for &x in &f32_exp_xs {
                let w_e = Real::exp(x, mode).0;
                let w_2 = Real::exp2(x, mode).0;
                let w_10 = Real::exp10(x, mode).0;
                assert_eq!(fesetround(rc), 0);
                let (g_e, g_2, g_10) = (m::expf(x), m::exp2f(x), m::exp10f(x));
                assert_eq!(fesetround(0), 0);
                if x.is_nan() {
                    assert!(g_e.is_nan() && g_2.is_nan() && g_10.is_nan());
                } else {
                    assert_eq!(g_e.to_bits(), w_e.to_bits(), "expf({x:e}) {mode:?} fma={fma}");
                    assert_eq!(g_2.to_bits(), w_2.to_bits(), "exp2f({x:e}) {mode:?} fma={fma}");
                    assert_eq!(g_10.to_bits(), w_10.to_bits(), "exp10f({x:e}) {mode:?} fma={fma}");
                }
            }
            for &x in &f32_log1p_xs {
                let w = Real::log1p(x, mode).0;
                assert_eq!(fesetround(rc), 0);
                let g = m::log1pf(x);
                assert_eq!(fesetround(0), 0);
                assert_eq!(g.to_bits(), w.to_bits(), "log1pf({x:e}) {mode:?} fma={fma}");
            }
            for &x in &f32_erf_xs {
                let we = niji_math::special::erf(x, mode).0;
                let wc = niji_math::special::erfc(x, mode).0;
                assert_eq!(fesetround(rc), 0);
                let (ge, gc) = (m::erff(x), m::erfcf(x));
                assert_eq!(fesetround(0), 0);
                assert_eq!(ge.to_bits(), we.to_bits(), "erff({x:e}) {mode:?} fma={fma}");
                assert_eq!(gc.to_bits(), wc.to_bits(), "erfcf({x:e}) {mode:?} fma={fma}");
            }
            for &x in &f32_lg_xs {
                let ((w, _), ws) = niji_math::special::lgamma(x, mode);
                assert_eq!(fesetround(rc), 0);
                let g = m::lgammaf(x);
                assert_eq!(fesetround(0), 0);
                assert_eq!(g.to_bits(), w.to_bits(), "lgammaf({x:e}) {mode:?} fma={fma}");
                assert_eq!(niji_boundary::data::signgam.load(Ordering::Relaxed), ws, "lgammaf signgam({x:e}) {mode:?} fma={fma}");
                assert_eq!(niji_boundary::data::__signgam.load(Ordering::Relaxed), ws, "lgammaf __signgam({x:e}) {mode:?} fma={fma}");
            }
            for &x in &f64_lg_xs {
                let ((w, _), ws) = niji_math::special::lgamma(x, mode);
                assert_eq!(fesetround(rc), 0);
                let g = m::lgamma(x);
                assert_eq!(fesetround(0), 0);
                assert_eq!(g.to_bits(), w.to_bits(), "lgamma({x:e}) {mode:?} fma={fma}");
                assert_eq!(niji_boundary::data::signgam.load(Ordering::Relaxed), ws, "lgamma signgam({x:e}) {mode:?} fma={fma}");
                assert_eq!(niji_boundary::data::__signgam.load(Ordering::Relaxed), ws, "lgamma __signgam({x:e}) {mode:?} fma={fma}");
            }
        }

        // Real FMA/SSE2 exp10, log2, and tan accuracy checks (exercises fused::exp10_leaf_reduce,
        // fused::log2_lead_sq, and tan_from single-division correction directly).
        for &x in &[
            1.234_567_890_123_456_7_f64,
            -core::f64::consts::E,
            17.314_159_265_358_979,
            123.456_789_012_345_67,
        ] {
            let (w, _) = niji_math::real::Real::exp10(x, Rounding::Nearest);
            assert_eq!(m::exp10(x).to_bits(), w.to_bits(), "exp10({x:e}) fma={fma}");
        }
        for i in 0..32u32 {
            // Sweep inside bin 76 (th == 0) where Fast2Sum's vl carries up to 0.5 ulp(sh).
            let x = 1.006_55 + f64::from(i) * 0.000_017;
            let (w, _) = niji_math::real::Real::log2(x, Rounding::Nearest);
            assert_eq!(m::log2(x).to_bits(), w.to_bits(), "log2({x:e}) fma={fma}");
        }
        for &x in &[
            97.0 * core::f64::consts::FRAC_PI_2 / 32.0 - 0.024,
            33.0 * core::f64::consts::FRAC_PI_2 / 32.0 - 0.02,
            1.234_567_89,
            -4.736_123_45,
        ] {
            let (w, _) = niji_math::real::Real::tan(x, Rounding::Nearest);
            assert_eq!(m::tan(x).to_bits(), w.to_bits(), "tan({x:e}) fma={fma}");
        }

        // Exact cases raise zero flags; evaluate each call inside the loop so feclearexcept does
        // not wipe prior calls' flags before fetestexcept runs.
        type ExactF32 = (&'static str, fn() -> f32, f32);
        type ExactF64 = (&'static str, fn() -> f64, f64);
        let exact_f32: [ExactF32; 7] = [
            ("exp2f(3)", || m::exp2f(3.0), 8.0),
            ("exp10f(3)", || m::exp10f(3.0), 1000.0),
            ("log1pf(0)", || m::log1pf(0.0), 0.0),
            ("erff(0)", || m::erff(0.0), 0.0),
            ("erfcf(0)", || m::erfcf(0.0), 1.0),
            ("lgammaf(1)", || m::lgammaf(1.0), 0.0),
            ("lgammaf(2)", || m::lgammaf(2.0), 0.0),
        ];
        for (name, call, want) in exact_f32 {
            feclearexcept(FE_ALL);
            let got = call();
            assert_eq!(got.to_bits(), want.to_bits(), "{name} fma={fma}");
            assert_eq!(fetestexcept(FE_ALL), 0, "{name} raised flags fma={fma}");
        }
        let exact_f64: [ExactF64; 2] = [
            ("lgamma(1)", || m::lgamma(1.0), 0.0),
            ("lgamma(2)", || m::lgamma(2.0), 0.0),
        ];
        for (name, call, want) in exact_f64 {
            feclearexcept(FE_ALL);
            let got = call();
            assert_eq!(got.to_bits(), want.to_bits(), "{name} fma={fma}");
            assert_eq!(fetestexcept(FE_ALL), 0, "{name} raised flags fma={fma}");
        }

        // Interior points raise FE_INEXACT alone.
        feclearexcept(FE_ALL);
        let _ = m::log1pf(0.5);
        assert_eq!(fetestexcept(FE_ALL), FE_INEXACT, "log1pf(0.5) flags fma={fma}");
        feclearexcept(FE_ALL);
        let _ = m::erff(0.5);
        assert_eq!(fetestexcept(FE_ALL), FE_INEXACT, "erff(0.5) flags fma={fma}");
        feclearexcept(FE_ALL);
        let _ = m::erff(5.0);
        assert_eq!(fetestexcept(FE_ALL), FE_INEXACT, "erff(5.0) flags fma={fma}");
        feclearexcept(FE_ALL);
        let _ = m::erfcf(1.5);
        assert_eq!(fetestexcept(FE_ALL), FE_INEXACT, "erfcf(1.5) flags fma={fma}");
        feclearexcept(FE_ALL);
        let _ = m::erfcf(-5.0);
        assert_eq!(fetestexcept(FE_ALL), FE_INEXACT, "erfcf(-5.0) flags fma={fma}");
        feclearexcept(FE_ALL);
        let _ = m::lgammaf(-2.5);
        assert_eq!(fetestexcept(FE_ALL), FE_INEXACT, "lgammaf(-2.5) flags fma={fma}");
        feclearexcept(FE_ALL);
        let _ = m::lgamma(-2.5);
        assert_eq!(fetestexcept(FE_ALL), FE_INEXACT, "lgamma(-2.5) flags fma={fma}");

        // Domain/pole errors set flags + errno cleanly.
        niji_boundary::errno::set_raw(0);
        feclearexcept(FE_ALL);
        assert!(m::log1pf(-2.0).is_nan());
        assert_eq!(fetestexcept(FE_ALL), FE_INVALID, "log1pf(-2) flags fma={fma}");
        assert_eq!(niji_boundary::errno::get(), EDOM, "log1pf(-2) errno fma={fma}");

        niji_boundary::errno::set_raw(0);
        feclearexcept(FE_ALL);
        assert!(m::lgammaf(-2.0).is_infinite());
        assert_eq!(fetestexcept(FE_ALL), FE_DIVBYZERO, "lgammaf(-2) flags fma={fma}");
        assert_eq!(niji_boundary::errno::get(), ERANGE, "lgammaf(-2) errno fma={fma}");

        niji_boundary::errno::set_raw(0);
        feclearexcept(FE_ALL);
        assert!(m::lgamma(-2.0).is_infinite());
        assert_eq!(fetestexcept(FE_ALL), FE_DIVBYZERO, "lgamma(-2) flags fma={fma}");
        assert_eq!(niji_boundary::errno::get(), ERANGE, "lgamma(-2) errno fma={fma}");
    }
    if has_fma {
        assert!(selftest::set_math_fma(true));
    }
}
