//! The `double` `pow` quick phase (D-10.51, D-10.62; `pow`'s tier 1) in its
//! FMA build through the boundary (the SSE2 build's own tests are in `niji-math`'s
//! `fast64/quick_pow/tests.rs`), and the `pow` entry over the tiers. Clause: s10_0_f_0 (§10.2
//! pow, D-10.3): every value the quick phase returns is the correctly rounded `x^y`, so its two
//! builds are bit-identical wherever both answer. `NIJI_POW_SWEEP=<n>` sets the entry sweep's
//! operand count per set (default 50000; the 10^8 job passes 25000000).

// Sample generation is bit-level arithmetic on bounded values.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::as_conversions)]
// pow is libniji's own C entry (m::pow): keep LLVM from treating it as a builtin.
#![no_builtins]

use niji_boundary::posix::s10_math_gen as m;
use niji_boundary::selftest;
use niji_boundary::sys::CSys;
use niji_math::real::Real;
use niji_math::status::Rounding;
use niji_rt::fpu;

/// Serialises the tests that switch the process-wide build.
static BUILD: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// xorshift64 over `[lo, hi)`.
fn uniform(n: usize, seed: u64, lo: f64, hi: f64) -> impl Iterator<Item = f64> {
    let mut st = seed;
    (0..n).map(move |_| {
        st ^= st << 13;
        st ^= st >> 7;
        st ^= st << 17;
        lo + (hi - lo) * (f64::from_bits(0x3ff0_0000_0000_0000 | (st >> 12)) - 1.0)
    })
}

/// The cbench box, x near 1 with large y, results near overflow and near underflow.
fn operands(n: usize, seed: u64) -> impl Iterator<Item = (f64, f64)> {
    let box_ = uniform(n, seed, 0.01, 10.0).zip(uniform(n, seed + 1, -10.0, 10.0));
    let near1 = uniform(n, seed + 2, 1.0 - 1.0 / 256.0, 1.0 + 1.0 / 128.0).zip(uniform(n, seed + 3, -3000.0, 3000.0));
    let big = uniform(n, seed + 4, 1.5, 10.0).zip(uniform(n, seed + 5, 0.0, 1e-3)).map(|(x, d)| (x, 707.0 / x.ln() * (1.0 - d)));
    let tiny = uniform(n, seed + 6, 1.5, 10.0).zip(uniform(n, seed + 7, 0.0, 1e-3)).map(|(x, d)| (x, -707.0 / x.ln() * (1.0 - d)));
    box_.chain(near1).chain(big).chain(tiny)
}

/// Runs `f` with the FMA build selected, or `None` (printed) on a CPU without FMA.
fn with_fma<T>(f: impl FnOnce() -> T) -> Option<T> {
    let _held = BUILD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if !selftest::set_math_fma(true) {
        eprintln!("SKIP: this CPU has no FMA (or the OS does not save the AVX state)");
        return None;
    }
    assert!(selftest::math_fma(), "set_math_fma(true) did not select the FMA build");
    let out = f();
    assert!(selftest::set_math_fma(false));
    Some(out)
}

/// The FMA build's quick answers against the correctly rounded `pow` (the accurate path), bit for
/// bit, and its fallback on the cbench box (model `c − 1 ≈ 0.008%`, asserted at most 0.1%).
/// Clause: s10_0_f_0.
#[test]
fn pow_quick_fma_matches_correctly_rounded_pow() {
    let n = 50_000usize;
    let Some(miss) = with_fma(|| {
        let mut miss = 0usize;
        for (i, (x, y)) in operands(n, 0x2545_f491_4f6c_dd1d).enumerate() {
            match selftest::pow_quick(x, y) {
                Some(v) => {
                    let e = Real::pow(x, y, Rounding::Nearest).0;
                    assert_eq!(v.to_bits(), e.to_bits(), "FMA quick pow({x:e}, {y:e}): {v:e}, correctly rounded {e:e}");
                }
                None if i < n => miss += 1,
                None => {}
            }
        }
        miss
    }) else {
        return;
    };
    eprintln!("quick pow FMA: fallback {miss} of {n} on the cbench box");
    assert!(miss * 1000 <= n, "FMA fallback {miss} of {n} above 0.1%");
}

/// The `pow` entry (both builds; quick phase, tier 2, accurate path) against the correctly rounded
/// `pow`, bit for bit, over `4·NIJI_POW_SWEEP` operands per build; exact cases keep their
/// exact results, and subnormal `x` is rounded correctly. Clause: s10_0_f_0.
#[test]
fn pow_entry_tiers_round_correctly() {
    let n = std::env::var("NIJI_POW_SWEEP").ok().and_then(|s| s.parse().ok()).unwrap_or(50_000usize);
    let check = |build: &str| {
        for (x, y) in operands(n, 0x9e37_79b9_7f4a_7c15) {
            let e = Real::pow(x, y, Rounding::Nearest).0;
            assert_eq!(m::pow(x, y).to_bits(), e.to_bits(), "{build} pow({x:e}, {y:e}) entry misrounded");
        }
        for (x, y, want) in [(4.0, 0.5, 2.0), (4.0, 1.5, 8.0), (16.0, 0.25, 2.0), (3.0, 2.0, 9.0), (1.0 + f64::EPSILON, 2.0, 1.0 + 2.0 * f64::EPSILON)] {
            assert_eq!(m::pow(x, y).to_bits(), f64::to_bits(want), "{build} pow({x:e}, {y:e}) exact case");
        }
        // Subnormal x: outside the quick log's normal-x reduction, so the domain check must
        // route them past the quick phase.
        for (x, y) in [(5e-324, 0.3), (2.0e-310, 0.75), (2.0e-310, -0.01)] {
            let e = Real::pow(x, y, Rounding::Nearest).0;
            assert_eq!(m::pow(x, y).to_bits(), e.to_bits(), "{build} pow({x:e}, {y:e}) subnormal x misrounded");
        }
    };
    {
        let _held = BUILD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let had = selftest::math_fma();
        assert!(selftest::set_math_fma(false));
        check("SSE2");
        assert!(selftest::set_math_fma(had));
    }
    with_fma(|| check("FMA"));
}

/// Directed rounding directions with their MXCSR control words (all traps masked, no FTZ/DAZ).
const DIRECTED: [(Rounding, u32); 3] = [(Rounding::Down, 0x3f80), (Rounding::Up, 0x5f80), (Rounding::Zero, 0x7f80)];

// ARCH(x86_64): sets the caller's MXCSR around the calls.
fn in_word<T>(mxcsr: u32, f: impl FnOnce() -> T) -> T {
    let saved = fpu::enter_default(&CSys);
    fpu::leave(&CSys, mxcsr);
    let v = f();
    fpu::leave(&CSys, saved);
    v
}

/// Directed rounding for `pow`: in every directed direction and both builds, `pow_directed`
/// returns only correctly rounded results, answers > 95% on the cbench box, declines exact and
/// special cases, and `m::pow` matches `Real::pow` bit for bit. Clause: s10_0_f_0.
#[test]
fn pow_directed_rounds_correctly_in_both_builds() {
    let n = 2_000usize;
    let xs: Vec<(f64, f64)> = operands(n, 0x51ed_270b_2756_5f1d).collect();
    // Breakpoints (1 + 2^-k)^(1 + 2^-k) = (1 + 2^-k) + 2^(-2k) + ... (within 2^-70 of an exact
    // double): must decline in every directed mode and build (catches skipped rounding test or
    // wrong directed shift sign h).
    let breakpoints: Vec<(f64, f64)> = (35..=52).map(|k| {
        let v = 1.0 + 2f64.powi(-k);
        (v, v)
    }).collect();
    let specials = [(4.0, 0.5), (3.0, 2.0), (1.0, 0.3), (0.0, 0.3), (-2.0, 0.3), (2.0, 1.0 / 2048.0), (2.0, 1.0 + 1.0 / 2048.0)];
    let wants: Vec<Vec<f64>> = DIRECTED.iter().map(|&(mode, _)| xs.iter().map(|&(x, y)| Real::pow(x, y, mode).0).collect()).collect();
    let bp_wants: Vec<Vec<f64>> = DIRECTED.iter().map(|&(mode, _)| breakpoints.iter().map(|&(x, y)| Real::pow(x, y, mode).0).collect()).collect();
    let sp_wants: Vec<Vec<f64>> = DIRECTED.iter().map(|&(mode, _)| specials.iter().map(|&(x, y)| Real::pow(x, y, mode).0).collect()).collect();
    let check_build = |build: &str, fma: bool| {
        for (mi, &(mode, word)) in DIRECTED.iter().enumerate() {
            let got: Vec<(Option<f64>, f64)> = in_word(word, || xs.iter().map(|&(x, y)| (selftest::pow_directed(x, y, mode), m::pow(x, y))).collect());
            let mut box_miss = 0usize;
            for (i, ((&(x, y), (quick, entry)), &want)) in xs.iter().zip(got).zip(&wants[mi]).enumerate() {
                match quick {
                    Some(v) => assert_eq!(v.to_bits(), want.to_bits(), "{build} directed quick pow({x:e}, {y:e}) {mode:?}: {v:e}, want {want:e}"),
                    None if i < n => box_miss += 1,
                    None => {}
                }
                assert_eq!(entry.to_bits(), want.to_bits(), "{build} entry pow({x:e}, {y:e}) {mode:?}: {entry:e}, want {want:e}");
            }
            let limit = if fma { n / 50 } else { n / 20 };
            assert!(box_miss <= limit, "{build} directed pow {mode:?} declined {box_miss} of {n} (above {limit})");
            let bp: Vec<(Option<f64>, f64)> = in_word(word, || breakpoints.iter().map(|&(x, y)| (selftest::pow_directed(x, y, mode), m::pow(x, y))).collect());
            for ((&(x, y), (quick, entry)), &want) in breakpoints.iter().zip(bp).zip(&bp_wants[mi]) {
                assert!(quick.is_none(), "{build} directed pow({x:e}, {y:e}) {mode:?} decided {:e} next to a rounding boundary", quick.unwrap_or(f64::NAN));
                assert_eq!(entry.to_bits(), want.to_bits(), "{build} entry pow({x:e}, {y:e}) {mode:?} breakpoint mismatch");
            }
            let sp: Vec<(Option<f64>, f64)> = in_word(word, || specials.iter().map(|&(x, y)| (selftest::pow_directed(x, y, mode), m::pow(x, y))).collect());
            for ((&(x, y), (quick, entry)), &want) in specials.iter().zip(sp).zip(&sp_wants[mi]) {
                assert_eq!(quick, None, "{build} directed pow({x:e}, {y:e}) {mode:?} must decline special/exact case");
                if want.is_nan() {
                    assert!(entry.is_nan(), "{build} entry pow({x:e}, {y:e}) {mode:?} not NaN");
                } else {
                    assert_eq!(entry.to_bits(), want.to_bits(), "{build} entry pow({x:e}, {y:e}) {mode:?} special mismatch");
                }
            }
        }
    };
    {
        let _held = BUILD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let had = selftest::math_fma();
        assert!(selftest::set_math_fma(false));
        check_build("SSE2", false);
        assert!(selftest::set_math_fma(had));
    }
    with_fma(|| check_build("FMA", true));
}
