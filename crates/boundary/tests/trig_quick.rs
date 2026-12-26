//! The `double` sin, cos, tan, sincos quick phase (D-10.51, D-10.61; their
//! tier 1) in both builds through the boundary (the FMA build needs the startup dispatch, so its
//! tests live here; the SSE2 build's own tests are in `niji-math`'s `trig/quick/tests.rs`).
//! Clauses: s10_0_f_0 (D-10.3: every value the quick phase returns is the correctly rounded
//! result, so its two builds are bit-identical wherever both answer) and s10_3_c_r4 (exact
//! reduction for huge arguments: the integer Payne-Hanek path).

// Sample generation is bit-level arithmetic on bounded values.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::as_conversions)]
// sin/cos/tan/sinf/cosf/tanf are libniji's C entries: keep LLVM from folding them as builtins.
#![no_builtins]

use niji_boundary::posix::s10_math_gen as m;
use niji_boundary::selftest;
use niji_boundary::sys::CSys;
use niji_math::real::Real;
use niji_math::status::Rounding;
use niji_rt::fpu;

/// xorshift64 states from `seed`.
fn bits(n: usize, seed: u64) -> impl Iterator<Item = u64> {
    let mut st = seed;
    (0..n).map(move |_| {
        st ^= st << 13;
        st ^= st >> 7;
        st ^= st << 17;
        st
    })
}

/// Uniform over `[lo, hi)`.
fn uniform(n: usize, seed: u64, lo: f64, hi: f64) -> impl Iterator<Item = f64> {
    bits(n, seed).map(move |b| lo + (hi - lo) * (f64::from_bits(0x3ff0_0000_0000_0000 | (b >> 12)) - 1.0))
}

/// Uniform bit patterns over `[2^-30, 2^1024)`, either sign: every reduction path, mostly the
/// huge one (Payne-Hanek, `|x| >= 2^20`).
fn uniform_bits(n: usize, seed: u64) -> impl Iterator<Item = f64> {
    let lo = f64::powi(2.0, -30).to_bits();
    let span = f64::MAX.to_bits() + 1 - lo;
    bits(n, seed).map(move |b| {
        let x = f64::from_bits(lo + (b >> 1) % span);
        if b & 1 == 0 { x } else { -x }
    })
}

const NAMES: [&str; 3] = ["sin", "cos", "tan"];

/// The correctly rounded result (today's tier, else the accurate path).
// opaque-ok: `niji_math::trig::{sin,cos,tan}(x, Rounding)` are mangled two-argument Rust
// functions, not the C names, so LLVM cannot fold them as its `sin`/`cos`/`tan` builtins.
fn cr(which: u8, x: f64) -> f64 {
    match which {
        0 => niji_math::trig::sin(x, Rounding::Nearest).0,
        1 => niji_math::trig::cos(x, Rounding::Nearest).0,
        _ => niji_math::trig::tan(x, Rounding::Nearest).0,
    }
}

/// Held while a test needs one build to stay selected (the choice is process-wide).
static BUILD: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Run `f` with the build `fma` forced, then restore the startup decision; `None` when FMA is
/// asked for and absent.
fn with_build<T>(fma: bool, f: impl FnOnce() -> T) -> Option<T> {
    let _held = BUILD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let had = selftest::math_fma();
    if !selftest::set_math_fma(fma) {
        eprintln!("SKIP: this CPU (or its OS) has no FMA; only the SSE2 build exists here");
        return None;
    }
    assert_eq!(selftest::math_fma(), fma, "set_math_fma({fma}) did not select that build");
    let v = f();
    assert!(selftest::set_math_fma(had));
    Some(v)
}

/// Check every answer of the selected build against the correctly rounded result; returns the
/// number of declines.
fn check(build: &str, which: u8, xs: impl Iterator<Item = f64>) -> usize {
    let mut miss = 0usize;
    for x in xs {
        match selftest::trig_quick(which, x) {
            Some(v) => {
                let e = cr(which, x);
                assert_eq!(v.to_bits(), e.to_bits(), "{build} quick {}({x:e} = {:#x}): {v:e}, correctly rounded {e:e}", NAMES[which as usize], x.to_bits());
            }
            None => miss += 1,
        }
    }
    miss
}

// s10_0_f_0, s10_3_c_r4: the FMA build returns only correctly rounded values, on the cbench
// range, a wide range and the huge (Payne-Hanek) range, and answers at least 97.5% of
// uniform [-10, 10] (the fallback stays the cold path); sincos returns sin's and cos's answers.
#[test]
fn trig_quick_fma_build_rounds_correctly() {
    let Some(()) = with_build(true, || {
        for which in 0..3u8 {
            let n = 1_000_000;
            let miss = check("FMA", which, uniform(n, 1 + u64::from(which), -10.0, 10.0));
            eprintln!("quick {} FMA: fallback {miss} of {n} on uniform [-10, 10]", NAMES[which as usize]);
            assert!(miss * 40 < n, "FMA {} fallback {miss} of {n} not under 2.5%", NAMES[which as usize]);
            check("FMA", which, uniform(200_000, 11, -1e6, 1e6));
            check("FMA", which, uniform_bits(200_000, 13 + u64::from(which)));
        }
        let mut both = 0usize;
        for x in uniform(200_000, 17, -10.0, 10.0).chain(uniform_bits(50_000, 19)) {
            if let Some((s, c)) = selftest::sincos_quick(x) {
                both += 1;
                assert_eq!((Some(s.to_bits()), Some(c.to_bits())), (selftest::trig_quick(0, x).map(f64::to_bits), selftest::trig_quick(1, x).map(f64::to_bits)), "FMA quick sincos({x:e} = {:#x})", x.to_bits());
            }
        }
        assert!(both > 200_000, "only {both} sincos answers");
    }) else {
        return;
    };
}

// s10_0_f_0: both builds on one sample: wherever both answer, the bits agree (D-10.50: a build
// never changes a result).
#[test]
fn trig_quick_builds_agree() {
    let xs: Vec<f64> = uniform(100_000, 23, -10.0, 10.0).chain(uniform_bits(100_000, 29)).collect();
    for which in 0..3u8 {
        let run = |fma| with_build(fma, || xs.iter().map(|&x| selftest::trig_quick(which, x)).collect::<Vec<_>>());
        let (Some(plain), Some(fused)) = (run(false), run(true)) else { return };
        let mut both = 0usize;
        for (i, &x) in xs.iter().enumerate() {
            if let (Some(a), Some(b)) = (plain[i], fused[i]) {
                both += 1;
                assert_eq!(a.to_bits(), b.to_bits(), "{}({x:e} = {:#x}): SSE2 build {a:e}, FMA build {b:e}", NAMES[which as usize], x.to_bits());
            }
        }
        assert!(both > 190_000, "only {both} operands answered by both builds");
    }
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

// s10_0_f_0, s10_3_c_r4: in each directed rounding mode and build, the double sin/cos/tan
// directed quick phases return only correctly rounded results (including huge Payne-Hanek inputs
// and near-2^-26 inputs sensitive to the directed index shift), answer > 92% on [-10, 10], and
// the C entries match Real::{sin,cos,tan} bit for bit.
#[test]
fn trig_directed_rounds_correctly_in_both_builds() {
    let n = 4_000usize;
    let mut xs: Vec<f64> = uniform(n, 0x51ed_270b_2756_5f1d, -10.0, 10.0)
        .chain(uniform(1_000, 31, -1e6, 1e6))
        .chain(uniform_bits(1_000, 37))
        .collect();
    // 2^-26 + 2^-70 catches a missing h = ±0.5 shift in FE_UPWARD (kd jumps to 1, losing bits
    // below 2^-57 in t1 = x - P1); huge input exercises directed Payne-Hanek.
    xs.extend([
        2f64.powi(-26) + 2f64.powi(-70),
        -(2f64.powi(-26) + 2f64.powi(-70)),
        2f64.powi(-25),
        -2f64.powi(-25),
        6_381_956_970_095_103.0 * 2f64.powi(797),
    ]);
    let specials = [0.0, -0.0, 2f64.powi(-30), -2f64.powi(-30), f64::NAN, f64::INFINITY, f64::NEG_INFINITY];
    // cos(±2^-26) = (1 - 2^-53) + 2^-108.58: within 2^-108 of an exact double, so cos_directed
    // must decline (catches RHO_DIR = 0 or a skipped rounding test).
    let cos_bps = [2f64.powi(-26), -2f64.powi(-26)];
    let wants: Vec<Vec<Vec<f64>>> = (0..3u8)
        .map(|which| {
            DIRECTED
                .iter()
                .map(|&(mode, _)| {
                    xs.iter()
                        .map(|&x| match which {
                            0 => niji_math::trig::sin(x, mode).0,
                            1 => niji_math::trig::cos(x, mode).0,
                            _ => niji_math::trig::tan(x, mode).0,
                        })
                        .collect()
                })
                .collect()
        })
        .collect();
    let run_build = |build: &str| {
        for which in 0..3u8 {
            for (mi, &(mode, word)) in DIRECTED.iter().enumerate() {
                let got: Vec<(Option<f64>, f64)> = in_word(word, || {
                    xs.iter()
                        .map(|&x| {
                            let e = match which {
                                0 => m::sin(x),
                                1 => m::cos(x),
                                _ => m::tan(x),
                            };
                            (selftest::trig_directed(which, x, mode), e)
                        })
                        .collect()
                });
                let mut miss = 0usize;
                for (i, ((&x, (quick, entry)), &want)) in xs.iter().zip(got).zip(&wants[which as usize][mi]).enumerate() {
                    match quick {
                        Some(v) => assert_eq!(v.to_bits(), want.to_bits(), "{build} directed quick {}({x:e} = {:#x}) {mode:?}: {v:e}, want {want:e}", NAMES[which as usize], x.to_bits()),
                        None if i < n => miss += 1,
                        None => {}
                    }
                    assert_eq!(entry.to_bits(), want.to_bits(), "{build} entry {}({x:e} = {:#x}) {mode:?}: {entry:e}, want {want:e}", NAMES[which as usize], x.to_bits());
                }
                let limit = if which == 2 { n * 8 / 100 } else { n * 5 / 100 };
                assert!(miss <= limit, "{build} directed {} {mode:?} declined {miss} of {n} (above {limit})", NAMES[which as usize]);
                let sp: Vec<Option<f64>> = in_word(word, || specials.iter().map(|&x| selftest::trig_directed(which, x, mode)).collect());
                for (&x, q) in specials.iter().zip(sp) {
                    assert_eq!(q, None, "{build} directed {}({x:e}) {mode:?} must decline outside domain", NAMES[which as usize]);
                }
                if which == 1 {
                    let bp: Vec<(Option<f64>, f64)> = in_word(word, || cos_bps.iter().map(|&x| (selftest::trig_directed(1, x, mode), m::cos(x))).collect());
                    for (&x, (q, e)) in cos_bps.iter().zip(bp) {
                        assert!(q.is_none(), "{build} directed cos({x:e}) {mode:?} decided {:e} next to a rounding boundary", q.unwrap_or(f64::NAN));
                        let want = Real::cos(x, mode).0;
                        assert_eq!(e.to_bits(), want.to_bits(), "{build} entry cos({x:e}) {mode:?} breakpoint mismatch");
                    }
                }
            }
        }
    };
    let _ = with_build(false, || run_build("SSE2"));
    let _ = with_build(true, || run_build("FMA"));
}

// s10_0_f_0, s10_3_c_r4: in each directed rounding mode, the float sinf/cosf/tanf directed fast
// paths run in place, answer > 99.8% on [-100, 100], decline near-boundary cosf(±2^-11), handle
// large Payne-Hanek inputs, and match Real::{sin,cos,tan} bit for bit.
#[test]
fn trigf_directed_rounds_correctly_in_all_modes() {
    let n = 2_000usize;
    let mut xs: Vec<f32> = (0..n).map(|i| -100.0f32 + 200.0f32 * (i as f32) / (n as f32)).collect();
    xs.extend([
        2f32.powi(-26),
        -2f32.powi(-26),
        2f32.powi(-25),
        -2f32.powi(-25),
        f32::from_bits(0x48ff_ffff),
        f32::from_bits(0x4900_0000),
        f32::from_bits(0x4900_0001),
        core::f32::consts::FRAC_PI_2,
        core::f32::consts::PI,
    ]);
    for b in bits(500, 41) {
        let e = 146 + ((b >> 32) as u32 % 109);
        let v = f32::from_bits(((b as u32) & 0x807f_ffff) | (e << 23));
        xs.push(v);
    }
    let specials = [0.0f32, -0.0, f32::from_bits(1), f32::from_bits(0x327f_ffff), f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
    // cos(±2^-11) = (1 - 2^-23) + 2^-48.58 (21.3 double-ulps above an exact float, inside
    // TRIG_DIR_DELTA = 64): cosf_directed must decline (catches TRIG_DIR_DELTA = 0).
    let cosf_bps = [2f32.powi(-11), -2f32.powi(-11)];
    for which in 0..3u8 {
        for (mode, word) in DIRECTED {
            let got: Vec<(Option<f32>, f32)> = in_word(word, || {
                xs.iter()
                    .map(|&x| {
                        let e = match which {
                            0 => m::sinf(x),
                            1 => m::cosf(x),
                            _ => m::tanf(x),
                        };
                        (selftest::trigf_directed(which, x, mode), e)
                    })
                    .collect()
            });
            let mut miss = 0usize;
            for (i, (&x, (quick, entry))) in xs.iter().zip(got).enumerate() {
                let want = match which {
                    0 => Real::sin(x, mode).0,
                    1 => Real::cos(x, mode).0,
                    _ => Real::tan(x, mode).0,
                };
                match quick {
                    Some(v) => assert_eq!(v.to_bits(), want.to_bits(), "directed quick {}f({x:e} = {:#x}) {mode:?}: {v:e}, want {want:e}", NAMES[which as usize], x.to_bits()),
                    None if i < n && x.abs() >= 2f32.powi(-26) => miss += 1,
                    None => {}
                }
                assert_eq!(entry.to_bits(), want.to_bits(), "entry {}f({x:e} = {:#x}) {mode:?}: {entry:e}, want {want:e}", NAMES[which as usize], x.to_bits());
            }
            assert!(miss <= n / 250, "directed {}f {mode:?} declined {miss} of {n}", NAMES[which as usize]);
            let sp: Vec<Option<f32>> = in_word(word, || specials.iter().map(|&x| selftest::trigf_directed(which, x, mode)).collect());
            for (&x, q) in specials.iter().zip(sp) {
                assert_eq!(q, None, "directed {}f({x:e}) {mode:?} must decline outside domain", NAMES[which as usize]);
            }
            if which == 1 {
                let bp: Vec<(Option<f32>, f32)> = in_word(word, || cosf_bps.iter().map(|&x| (selftest::trigf_directed(1, x, mode), m::cosf(x))).collect());
                for (&x, (q, e)) in cosf_bps.iter().zip(bp) {
                    assert!(q.is_none(), "directed cosf({x:e}) {mode:?} decided {:e} next to a rounding boundary", q.unwrap_or(f32::NAN));
                    let want = Real::cos(x, mode).0;
                    assert_eq!(e.to_bits(), want.to_bits(), "entry cosf({x:e}) {mode:?} breakpoint mismatch");
                }
            }
        }
    }
}

/// The accuracy sweep (10^8 operands): `TRIG_QUICK_N` operands
/// (default 10^8) per function, distribution and build, over the threads available. Ignored in
/// the gate.
// s10_0_f_0, s10_3_c_r4: 0 mismatches against the correctly rounded sin, cos, tan in both builds.
#[test]
#[ignore = "accuracy job: run with --ignored (TRIG_QUICK_N operands per function, distribution and build)"]
fn trig_quick_accuracy_job() {
    let n: usize = std::env::var("TRIG_QUICK_N").ok().and_then(|s| s.parse().ok()).unwrap_or(100_000_000);
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    let per = n.div_ceil(threads);
    for fma in [false, true] {
        let name = if fma { "FMA" } else { "SSE2" };
        let Some(()) = with_build(fma, || {
            for which in 0..3u8 {
                for dist in 0..3u64 {
                    let miss: usize = std::thread::scope(|s| {
                        let hs: Vec<_> = (0..threads as u64)
                            .map(|t| {
                                s.spawn(move || {
                                    let seed = 0x9e37_79b9_7f4a_7c15 ^ (dist << 40) ^ (u64::from(which) << 48) ^ (t + 1);
                                    match dist {
                                        0 => check(name, which, uniform(per, seed, -10.0, 10.0)),
                                        1 => check(name, which, uniform(per, seed, -1048576.0, 1048576.0)),
                                        _ => check(name, which, uniform_bits(per, seed)),
                                    }
                                })
                            })
                            .collect();
                        hs.into_iter().map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).sum()
                    });
                    let total = per * threads;
                    let label = ["uniform [-10, 10]", "uniform [-2^20, 2^20]", "uniform bits over [2^-30, 2^1024)"][dist as usize];
                    eprintln!("quick {} {name}: {label}: {total} operands, 0 mismatches, fallback {miss} ({:.4}%)", NAMES[which as usize], miss as f64 * 100.0 / total as f64);
                }
            }
        }) else {
            continue;
        };
    }
}

// s10_0_f_0, s10_3_c_0: float sinf, cosf, tanf and sincosf in both FMA and SSE2 builds return
// bit-identical, correctly rounded results across round-to-nearest and all directed modes.
#[test]
fn trigf_fma_and_sse2_match_accurate_in_all_modes() {
    let mut xs: Vec<f32> = (0..4_000).map(|i| -10.0f32 + 20.0f32 * (i as f32) / 4_000.0).collect();
    xs.extend([
        0.0f32,
        -0.0,
        f32::from_bits(1),
        -f32::from_bits(1),
        2f32.powi(-26),
        -2f32.powi(-26),
        2f32.powi(-11),
        -2f32.powi(-11),
        core::f32::consts::FRAC_PI_2,
        -core::f32::consts::FRAC_PI_2,
        core::f32::consts::PI,
        -core::f32::consts::PI,
        f32::from_bits(0x48ff_ffff),
        f32::from_bits(0x4900_0000),
        f32::from_bits(0x4900_0001),
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
    ]);
    // Near multiples of pi/64 and large arguments (|x| >= 2^19).
    for k in 1..=128i32 {
        let base = (k as f64 * core::f64::consts::PI / 64.0) as f32;
        for d in -2i32..=2 {
            xs.push(f32::from_bits(base.to_bits().wrapping_add_signed(d)));
        }
    }
    for b in bits(400, 0x517c_c1b7_2722_0a95) {
        let e = 146 + ((b >> 32) as u32 % 109);
        xs.push(f32::from_bits(((b as u32) & 0x807f_ffff) | (e << 23)));
    }
    let wants_rn: Vec<(u32, u32, u32)> = xs
        .iter()
        .map(|&x| {
            (
                Real::sin(x, Rounding::Nearest).0.to_bits(),
                Real::cos(x, Rounding::Nearest).0.to_bits(),
                Real::tan(x, Rounding::Nearest).0.to_bits(),
            )
        })
        .collect();
    let wants_dir: Vec<Vec<(u32, u32, u32)>> = DIRECTED
        .iter()
        .map(|&(mode, _)| {
            xs.iter()
                .map(|&x| (Real::sin(x, mode).0.to_bits(), Real::cos(x, mode).0.to_bits(), Real::tan(x, mode).0.to_bits()))
                .collect()
        })
        .collect();
    let mut prev_rn: Option<Vec<(u32, u32, u32)>> = None;
    for fma in [false, true] {
        let name = if fma { "FMA" } else { "SSE2" };
        let Some(cur_rn) = with_build(fma, || {
            let mut got_rn = Vec::with_capacity(xs.len());
            for (i, &x) in xs.iter().enumerate() {
                let (s, c, t) = (m::sinf(x), m::cosf(x), m::tanf(x));
                let (mut sc_s, mut sc_c) = (0.0f32, 0.0f32);
                m::sincosf(x, &raw mut sc_s, &raw mut sc_c);
                let (ws, wc, wt) = wants_rn[i];
                if f32::from_bits(ws).is_nan() {
                    assert!(s.is_nan() && c.is_nan() && t.is_nan() && sc_s.is_nan() && sc_c.is_nan(), "{name} trigf({x:e}) not NaN");
                } else {
                    assert_eq!(s.to_bits(), ws, "{name} sinf({x:e} = {:#x}) RN mismatch", x.to_bits());
                    assert_eq!(c.to_bits(), wc, "{name} cosf({x:e} = {:#x}) RN mismatch", x.to_bits());
                    assert_eq!(t.to_bits(), wt, "{name} tanf({x:e} = {:#x}) RN mismatch", x.to_bits());
                    assert_eq!(sc_s.to_bits(), ws, "{name} sincosf.sin({x:e}) RN mismatch");
                    assert_eq!(sc_c.to_bits(), wc, "{name} sincosf.cos({x:e}) RN mismatch");
                }
                got_rn.push((s.to_bits(), c.to_bits(), t.to_bits()));
            }
            for (mi, &(mode, word)) in DIRECTED.iter().enumerate() {
                let got: Vec<(f32, f32, f32)> = in_word(word, || xs.iter().map(|&x| (m::sinf(x), m::cosf(x), m::tanf(x))).collect());
                for (i, (&x, (s, c, t))) in xs.iter().zip(got).enumerate() {
                    let (ws, wc, wt) = wants_dir[mi][i];
                    if f32::from_bits(ws).is_nan() {
                        assert!(s.is_nan() && c.is_nan() && t.is_nan(), "{name} trigf({x:e}) {mode:?} not NaN");
                    } else {
                        assert_eq!(s.to_bits(), ws, "{name} sinf({x:e}) {mode:?} mismatch");
                        assert_eq!(c.to_bits(), wc, "{name} cosf({x:e}) {mode:?} mismatch");
                        assert_eq!(t.to_bits(), wt, "{name} tanf({x:e}) {mode:?} mismatch");
                    }
                }
            }
            got_rn
        }) else {
            continue;
        };
        if let Some(ref base) = prev_rn {
            for (i, (&x, (&a, &b))) in xs.iter().zip(base.iter().zip(cur_rn.iter())).enumerate() {
                if !f32::from_bits(wants_rn[i].0).is_nan() {
                    assert_eq!(a, b, "trigf({x:e}) SSE2 vs FMA mismatch");
                }
            }
        }
        prev_rn = Some(cur_rn);
    }
}
