//! The `double` `atan`/`asin`/`acos`/`atan2`/`hypot` fast tier (`niji_math::invtrig`) against
//! the accurate path, spec §10.3 and D-10.13 (every result
//! correctly rounded): where a kernel answers it gives the accurate path's round-to-nearest
//! result bit for bit; hard cases (results next to a rounding boundary, exact roots, the table's
//! nodes, the window edges) are refused or settled right; random operands rarely fall back. The
//! exported entries (fast tier plus fallback) give the accurate path's bits in both builds of
//! the kernels (Dekker and FMA, D-10.25, switched by `selftest::set_math_fma`).
#![no_builtins] // calls to libc names (atan, hypot, ...) reach libniji's export, not LLVM's folding
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::as_conversions, clippy::cast_possible_truncation, clippy::cast_possible_wrap, clippy::cast_sign_loss, clippy::cast_precision_loss, clippy::arithmetic_side_effects, clippy::float_arithmetic, missing_docs)]

use niji_boundary::posix::s10_math_gen as m;
use niji_boundary::selftest;
use niji_math::status::Rounding;
use niji_math::hwop::SoftOps;
use niji_math::{invtrig, pow, trig};

#[path = "support/hypot_pairs.rs"]
mod hypot_pairs;

type K1 = fn(f64) -> Option<f64>;
type K2 = fn(f64, f64) -> Option<f64>;

/// xorshift64*: a fixed, reproducible operand stream.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    /// A random `double` of magnitude in `[2^lo, 2^hi)` (uniform exponent and significand, random sign).
    fn mag(&mut self, lo: i64, hi: i64) -> f64 {
        let r = self.next();
        let e = lo + (r >> 53) as i64 % (hi - lo);
        f64::from_bits((((1023 + e) as u64) << 52) | (self.next() >> 12) | (r & 1) << 63)
    }
}

fn accurate1(f: &str, x: f64) -> f64 {
    match f {
        "atan" => trig::atan::<f64>(x, Rounding::Nearest).0,
        "asin" => trig::asin::<f64>(x, Rounding::Nearest).0,
        _ => trig::acos::<f64>(x, Rounding::Nearest).0,
    }
}

fn accurate2(f: &str, a: f64, b: f64) -> f64 {
    if f == "atan2" { trig::atan2::<f64>(a, b, Rounding::Nearest).0 } else { pow::hypot_exact::<f64>(a, b, Rounding::Nearest).0 }
}

fn entry1(f: &str, x: f64) -> f64 {
    match f {
        "atan" => m::atan(x),
        "asin" => m::asin(x),
        _ => m::acos(x),
    }
}

fn entry2(f: &str, a: f64, b: f64) -> f64 {
    if f == "atan2" { m::atan2(a, b) } else { m::hypot(a, b) }
}

/// The kernel, where it answers, and the exported entry in the build in force give the accurate
/// path's bits. Returns whether the kernel answered.
fn check1(f: &str, k: K1, x: f64) -> bool {
    let want = accurate1(f, x);
    let got = k(x);
    if let Some(v) = got {
        assert_eq!(v.to_bits(), want.to_bits(), "{f}({x:e}) = {v:e} on the fast tier, accurate {want:e}: rounding test FAILED");
    }
    let e = entry1(f, x);
    assert_eq!(e.to_bits(), want.to_bits(), "{f}({x:e}) = {e:e} by the entry (fma {}), accurate {want:e}: entry FAILED", selftest::math_fma());
    got.is_some()
}

fn check2(f: &str, k: K2, a: f64, b: f64) -> bool {
    let want = accurate2(f, a, b);
    let got = k(a, b);
    if let Some(v) = got {
        assert_eq!(v.to_bits(), want.to_bits(), "{f}({a:e}, {b:e}) = {v:e} on the fast tier, accurate {want:e}: rounding test FAILED");
    }
    let e = entry2(f, a, b);
    assert_eq!(e.to_bits(), want.to_bits(), "{f}({a:e}, {b:e}) = {e:e} by the entry (fma {}), accurate {want:e}: entry FAILED", selftest::math_fma());
    got.is_some()
}

/// The builds to run: the baseline, and FMA when the CPU has it (printed when it does not).
fn builds() -> Vec<bool> {
    if selftest::set_math_fma(true) {
        vec![false, true]
    } else {
        println!("FMA build not tested: this CPU or OS has no FMA");
        vec![false]
    }
}

const N: usize = 100_000;

/// Operands whose result lies next to a midpoint between two `double`s: for tiny `x`,
/// `atan x = x − x^3/3 + ...` and `asin x = x + x^3/6 + ...`, so where `x^3/div` is `k + 1/2`
/// ulps of `x` the result sits within the next term (about `2^-52` ulp) of a midpoint. Around
/// each such crossing (exponents -27..=-24) the 129 nearest `double`s: the crossing moves by
/// `2^-52`..`2^-48` ulp per `double`, so the nearest ones lie within the kernel's own rounding
/// error of the midpoint, where only the rounding test's margin decides.
fn near_midpoints(div: f64) -> Vec<f64> {
    let mut v = Vec::new();
    for e in -27..=-24i32 {
        let ulp = 2f64.powi(e - 52);
        for k in 0..64u32 {
            let x0 = (div * (f64::from(k) + 0.5) * ulp).cbrt();
            if ((x0.to_bits() >> 52) as i64) - 1023 == i64::from(e) {
                v.extend((0..129u64).map(|d| f64::from_bits(x0.to_bits() - 64 + d)));
            }
        }
    }
    v
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Primitive Pythagorean triples `(a, b, c)` with `c` odd just below `2^53` and both legs above
/// `2^52`: `a^2 + b^2` takes 106 bits, so the kernel's double-double sum can be off by one unit
/// and the root's low word is then a tiny nonzero value instead of 0. Only the exact-root check's
/// floor keeps such a root (exact, so it must not raise inexact) from being answered.
fn big_triples() -> Vec<(f64, f64, f64)> {
    let mut v = Vec::new();
    for r in [2.0f64, 2.2, 2.414, 2.7] {
        let n0 = (2f64.powf(52.95) / (r * r + 1.0)).sqrt() as u64;
        for n in n0 - 300..n0 {
            let mut m = (n as f64 * r) as u64;
            if (m ^ n) & 1 == 0 {
                m += 1;
            }
            let c = m * m + n * n;
            if gcd(m, n) == 1 && c < 1 << 53 {
                v.push(((m * m - n * n) as f64, (2 * m * n) as f64, c as f64));
            }
        }
    }
    v
}

#[test]
fn double_invtrig_fast_tier_is_the_accurate_path_and_rarely_falls_back() {
    // Clauses: s10_3_c_0 (D-10.13).
    let one: [(&str, K1, (i64, i64)); 3] =
        [("atan", invtrig::atan_nearest, (-62, 62)), ("asin", |x| invtrig::asin_nearest(x, f64::sqrt), (-62, 0)), ("acos", |x| invtrig::acos_nearest(x, f64::sqrt), (-62, 0))];
    for fma in builds() {
        selftest::set_math_fma(fma);
        for (f, k, (lo, hi)) in one {
            let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ f.len() as u64);
            let mut answered = 0usize;
            for i in 0..N {
                // Half the operands log-uniform, half in [1/2, 1) (where asin/acos results vary most).
                let x = if i % 2 == 0 { rng.mag(lo, hi) } else { rng.mag(-1, 0) };
                answered += usize::from(check1(f, k, x));
            }
            // Outside the window: about 2/62 of the log-uniform half; the rounding test refuses ~2^-8.
            assert!(answered * 100 > N * 96, "{f}: fast tier answered {answered} of {N}");
            // Hard cases: the table's nodes j/64, the window edges, results next to a boundary
            // (atan x ≈ x − x^3/3 near 2^-26, asin/acos just below 1, atan just below 2^60).
            let mut hard = vec![1.0, 0.5, f64::from_bits(0x3c30_0000_0000_0000), f64::from_bits(0x43af_ffff_ffff_ffff)];
            hard.extend((0..=64).map(|j| f64::from(j) / 64.0));
            for d in 0..2000u64 {
                hard.extend([0x3e50_0000_0000_0000 + d, 0x3e4f_ffff_ffff_ffff - d, 0x3fef_ffff_ffff_ffff - d, 0x43af_ffff_ffff_ffff - d].map(f64::from_bits));
            }
            match f {
                "atan" => hard.extend(near_midpoints(3.0)),
                "asin" => hard.extend(near_midpoints(6.0)),
                _ => {}
            }
            for &x in &hard {
                check1(f, k, x);
                check1(f, k, -x);
            }
        }
        // atan(1/2) and atan(1): every operation up to the table add is exact; they still answer
        // (and raise inexact: the boundary test).
        assert!(invtrig::atan_nearest(0.5).is_some() && invtrig::atan_nearest(1.0).is_some(), "atan(1/2), atan(1) refused");
    }
    selftest::set_math_fma(false);
}

#[test]
fn double_atan2_hypot_fast_tier_is_the_accurate_path_and_rarely_falls_back() {
    // Clauses: s10_3_c_0 (D-10.13).
    let two: [(&str, K2); 2] = [("atan2", invtrig::atan2_nearest), ("hypot", |a, b| invtrig::hypot_nearest(a, b, f64::sqrt))];
    for fma in builds() {
        selftest::set_math_fma(fma);
        for (f, k) in two {
            let mut rng = Rng(0x6a09_e667_f3bc_c908 ^ f.len() as u64);
            let mut answered = 0usize;
            for _ in 0..N {
                let a = rng.mag(-40, 40);
                let e = ((a.to_bits() >> 52) & 0x7ff) as i64 - 1023;
                let b = rng.mag(e - 20, e + 20); // within 2^21 of each other: inside both windows
                answered += usize::from(check2(f, k, a, b));
            }
            assert!(answered * 100 > N * 98, "{f}: fast tier answered {answered} of {N}");
            // Hard cases: equal magnitudes, exact roots (scaled Pythagorean triples), roots
            // next to a double (1 + y^2/2 with y^2 near ulp(1)/2), the window edges.
            let mut hard: Vec<(f64, f64)> = vec![(1.0, 1.0), (1.0, f64::from_bits(0x3e10_0000_0000_0000))];
            for (p, q) in [(3.0, 4.0), (5.0, 12.0), (8.0, 15.0), (20.0, 21.0), (119.0, 120.0), (4_400_489.0, 4_399_920.0)] {
                for s in [-300, -1, 0, 7, 300] {
                    hard.push((p * 2f64.powi(s), q * 2f64.powi(s)));
                }
            }
            for d in 0..2000u64 {
                hard.push((1.0, f64::from_bits(0x3e50_0000_0000_0000 + d)));
                hard.push((f64::from_bits(0x3ff0_0000_0000_0000 + d), f64::from_bits(0x3ff0_0000_0000_0000 + d)));
                hard.push((f64::from_bits(0x2700_0000_0000_0000 + d), f64::from_bits(0x2700_0000_0000_0000 + 3 * d)));
            }
            for &(a, b) in &hard {
                for (sa, sb) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
                    check2(f, k, sa * a, sb * b);
                    check2(f, k, sb * b, sa * a);
                }
            }
        }
        for (a, b) in [(3.0, 4.0), (5.0, 12.0), (3.0 * 2f64.powi(-300), 4.0 * 2f64.powi(-300))] {
            assert_eq!(invtrig::hypot_nearest(a, b, f64::sqrt), None, "hypot({a:e}, {b:e}): an exact root must go to the accurate path (exact-root check FAILED)");
        }
        let triples = big_triples();
        assert!(triples.len() > 400, "only {} triples", triples.len());
        for (a, b, c) in triples {
            assert_eq!(invtrig::hypot_nearest(a, b, f64::sqrt), None, "hypot({a:e}, {b:e}) = {c:e} exactly: an exact root must go to the accurate path (exact-root check FAILED)");
            assert_eq!(m::hypot(a, b).to_bits(), c.to_bits(), "hypot({a:e}, {b:e}) by the entry (fma {fma}), exact root {c:e}: entry FAILED");
        }
        assert!(invtrig::hypot_nearest(1.0, f64::from_bits(0x3e10_0000_0000_0000), f64::sqrt).is_some(), "hypot(1, 2^-30) refused");
    }
    selftest::set_math_fma(false);
}

#[test]
fn double_atan_fast_tier_table_agrees_with_the_multiprecision_atan() {
    // Clauses: s10_3_c_0 (D-10.13). The accurate path reads the same `atan(j/64)` table as the
    // kernel, so agreement with it cannot catch a wrong entry: here each entry's neighbourhood
    // (operands within 1/128 of j/64) is checked against `mp::atan`, which uses no table,
    // rounded to nearest: the Dekker kernel directly, and the exported entry in each build.
    use niji_math::mp::{self, Mp};
    let mut rng = Rng(0x51_7cc1_b727_220a);
    for fma in builds() {
        selftest::set_math_fma(fma);
        for j in 1..=64u32 {
            for _ in 0..16 {
                let x = (f64::from(j) - 0.5 + (rng.next() >> 11) as f64 * 2f64.powi(-53)) / 64.0;
                let want: f64 = mp::round::<f64>(mp::atan(Mp::from_f64(x)), Rounding::Nearest).0;
                if let Some(v) = invtrig::atan_nearest(x) {
                    assert_eq!(v.to_bits(), want.to_bits(), "atan({x:e}) = {v:e} near node {j}/64, multiprecision {want:e}: table entry FAILED");
                }
                let e = m::atan(x);
                assert_eq!(e.to_bits(), want.to_bits(), "atan({x:e}) = {e:e} by the entry (fma {fma}) near node {j}/64, multiprecision {want:e}: table entry FAILED");
                // `|x| > 1` with `1/x` near the node: the folded `π/2 − atan(j/64)` entry.
                let xr = 1.0 / x;
                let want: f64 = mp::round::<f64>(mp::atan(Mp::from_f64(xr)), Rounding::Nearest).0;
                if let Some(v) = invtrig::atan_nearest(xr) {
                    assert_eq!(v.to_bits(), want.to_bits(), "atan({xr:e}) = {v:e} near 64/{j}, multiprecision {want:e}: folded table entry FAILED");
                }
                let e = m::atan(xr);
                assert_eq!(e.to_bits(), want.to_bits(), "atan({xr:e}) = {e:e} by the entry (fma {fma}) near 64/{j}, multiprecision {want:e}: folded table entry FAILED");
            }
        }
    }
    selftest::set_math_fma(false);
}

#[test]
fn double_atan_quick_phase_answers_alone_and_agrees_with_the_multiprecision_atan() {
    // Clauses: s10_3_c_0 (D-10.13, D-10.69). The quick phase without tier 2 behind it: it must
    // answer nearly every operand by itself (a quick phase that always refuses would hide behind
    // tier 2) and each answer must be the multiprecision `atan` rounded to nearest, also next to
    // every table node j/64 (where `|v|/|y|` is largest) and at the nodes themselves.
    use niji_math::mp::{self, Mp};
    let mut rng = Rng(0x2f1d_33a7_9b0c_51e3);
    let (mut answered, mut total) = (0usize, 0usize);
    let mut xs: Vec<f64> = (0..=64).map(|j| f64::from(j) / 64.0).filter(|&x| x > 0.0).collect();
    for j in 1..=64u32 {
        for _ in 0..64 {
            xs.push((f64::from(j) - 0.5 + (rng.next() >> 11) as f64 * 2f64.powi(-53)) / 64.0);
        }
    }
    for _ in 0..4096 {
        xs.push(rng.mag(-60, 0).abs());
    }
    for &x in &xs {
        let want: f64 = mp::round::<f64>(mp::atan(Mp::from_f64(x)), Rounding::Nearest).0;
        total += 1;
        if let Some(v) = invtrig::atan_quick_only(-x) {
            answered += 1;
            assert_eq!((-v).to_bits(), want.to_bits(), "atan(-{x:e}) = {v:e} by the quick phase, multiprecision -{want:e}: quick phase FAILED");
        }
    }
    // The test refuses about 2^-8 of operands (EPS = 2^-62 against a 2^-63 bound).
    assert!(answered * 100 > total * 98, "quick phase answered only {answered} of {total}: quick phase FAILED");
}

#[test]
fn double_asin_acos_quick_phase_answers_alone_and_agrees_with_accurate() {
    // Clauses: s10_3_c_0 (D-10.13). The division-free quick phase of asin and acos without tier 2:
    // must answer nearly every operand in both |x| <= 1/2 (direct polynomial) and 1/2 < |x| < 1
    // (half-angle sqrt with zero divisions) and match the accurate path bit for bit.
    let mut rng = Rng(0x7c15_4f6c_9e37_79b9);
    let mut small = vec![
        f64::from_bits(0x3c30_0000_0000_0000),
        f64::from_bits(0x3fdf_ffff_ffff_ffff),
        0.5,
    ];
    for _ in 0..2_500 {
        small.push(rng.mag(-60, -1));
    }
    let mids = near_midpoints(6.0);
    let mut large = vec![
        f64::from_bits(0x3fe0_0000_0000_0001),
        f64::from_bits(0x3fef_ffff_ffff_ffff),
    ];
    for _ in 0..2_500 {
        let m = 0.5 + (rng.next() >> 12) as f64 * 2f64.powi(-53);
        large.push(if rng.next() & 1 == 0 { m } else { -m });
    }
    for (label, xs) in [("small", &small), ("large", &large)] {
        let (mut as_hit, mut ac_hit) = (0usize, 0usize);
        for &x in xs {
            if let Some(v) = invtrig::asin_quick_only(x, f64::sqrt) {
                as_hit += 1;
                let want = accurate1("asin", x);
                assert_eq!(v.to_bits(), want.to_bits(), "asin_quick_only({x:e} = {:#x}) [{label}]: {v:e}, accurate {want:e}", x.to_bits());
            }
            if let Some(v) = invtrig::acos_quick_only(x, f64::sqrt) {
                ac_hit += 1;
                let want = accurate1("acos", x);
                assert_eq!(v.to_bits(), want.to_bits(), "acos_quick_only({x:e} = {:#x}) [{label}]: {v:e}, accurate {want:e}", x.to_bits());
            }
        }
        assert!(as_hit * 100 > xs.len() * 98, "asin_quick_only [{label}] answered only {as_hit} of {}", xs.len());
        assert!(ac_hit * 100 > xs.len() * 98, "acos_quick_only [{label}] answered only {ac_hit} of {}", xs.len());
    }
    // Near-midpoint operands (within 2^-42 ulp of a midpoint): quick phase declines or matches exact.
    for &x in &mids {
        if let Some(v) = invtrig::asin_quick_only(x, f64::sqrt) {
            let want = accurate1("asin", x);
            assert_eq!(v.to_bits(), want.to_bits(), "asin_quick_only({x:e} = {:#x}) [mids]: {v:e}, accurate {want:e}", x.to_bits());
        }
        if let Some(v) = invtrig::acos_quick_only(x, f64::sqrt) {
            let want = accurate1("acos", x);
            assert_eq!(v.to_bits(), want.to_bits(), "acos_quick_only({x:e} = {:#x}) [mids]: {v:e}, accurate {want:e}", x.to_bits());
        }
    }
    // Check both builds through the exported entries on edge points and specials.
    let edges = [0.0, -0.0, 1.0, -1.0, 1.5, -1.5, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.5, -0.5, f64::from_bits(0x3fef_ffff_ffff_ffff), -f64::from_bits(0x3fef_ffff_ffff_ffff)];
    for fma in builds() {
        selftest::set_math_fma(fma);
        for &x in small.iter().step_by(17).chain(large.iter().step_by(17)).chain(mids.iter().step_by(31)).chain(edges.iter()) {
            let (wa, wc) = (accurate1("asin", x), accurate1("acos", x));
            let (ga, gc) = (m::asin(x), m::acos(x));
            if wa.is_nan() {
                assert!(ga.is_nan(), "asin({x:e}) fma={fma} not NaN");
            } else {
                assert_eq!(ga.to_bits(), wa.to_bits(), "asin({x:e}) fma={fma} entry mismatch");
            }
            if wc.is_nan() {
                assert!(gc.is_nan(), "acos({x:e}) fma={fma} not NaN");
            } else {
                assert_eq!(gc.to_bits(), wc.to_bits(), "acos({x:e}) fma={fma} entry mismatch");
            }
        }
    }
    selftest::set_math_fma(false);
}

/// The `double` kernel `invtrig::hypot_rounded` (D-10.104) on the software root (`SoftOps`; the
/// boundary's test runs the hardware root) is the exact path (D-10.13) in every direction, value bits, flags and `errno`, and the fast entry gives its nearest result in both
/// builds: bit patterns, near-binade pairs at every magnitude, the gap boundary (26/27/28), ties
/// (triples with an odd 54-bit hypotenuse) and exact roots at several scales, overflow at
/// `DBL_MAX`, two subnormals (the `2^-1022` tininess edge) and a subnormal beside a normal.
#[test]
fn double_hypot_kernel_is_the_exact_path_in_every_direction() {
    // Clauses: s10_3_c_0 (D-10.104).
    let v = hypot_pairs::hard_pairs();
    let modes = [Rounding::Nearest, Rounding::Up, Rounding::Down, Rounding::Zero];
    for &(x, y) in &v {
        for (x, y) in [(x, y), (-y, x)] {
            for mode in modes {
                let (w, ws) = pow::hypot_exact::<f64>(x, y, mode);
                let (g, gs) = invtrig::hypot_rounded::<SoftOps>(x, y, mode).expect("a finite pair");
                assert!(g.to_bits() == w.to_bits() && gs == ws, "hypot({x:e}, {y:e}) {mode:?}: kernel {g:e} {gs:?}, exact {w:e} {ws:?}: kernel FAILED");
            }
            let w = pow::hypot_exact::<f64>(x, y, Rounding::Nearest).0;
            if let Some(f) = invtrig::hypot_nearest(x, y, f64::sqrt) {
                assert_eq!(f.to_bits(), w.to_bits(), "hypot({x:e}, {y:e}): fast entry {f:e}, exact {w:e}: fast FAILED");
            }
            for fma in builds() {
                selftest::set_math_fma(fma);
                assert_eq!(m::hypot(x, y).to_bits(), w.to_bits(), "hypot({x:e}, {y:e}) by the entry (fma {fma}): entry FAILED");
                // The directed entry runs the kernel in the selected build.
                for (rc, mode) in [(0x800, Rounding::Up), (0x400, Rounding::Down), (0xc00, Rounding::Zero)] {
                    let w = pow::hypot_exact::<f64>(x, y, mode).0;
                    assert_eq!(niji_boundary::posix::s10_math::fesetround(rc), 0);
                    let g = m::hypot(x, y);
                    assert_eq!(niji_boundary::posix::s10_math::fesetround(0), 0);
                    assert_eq!(g.to_bits(), w.to_bits(), "hypot({x:e}, {y:e}) {mode:?} by the entry (fma {fma}): directed entry FAILED");
                }
            }
        }
    }
    selftest::set_math_fma(false);
}

#[test]
fn double_asin_acos_atan_branchless_boundaries_and_flags() {
    // Clauses: s10_3_c_0 (D-10.13), s10_0_g_0 (IEEE 754 flags).
    use niji_boundary::posix::s10_math::{feclearexcept, fetestexcept};
    const FE_ALL: i32 = 0x3d;
    const FE_INEXACT: i32 = 0x20;
    let mut xs: Vec<f64> = Vec::new();
    // Dense sweep across the 0.5 branchless split, near 0, and near 1.
    for d in -256i64..=256 {
        let h = f64::from_bits(0x3fe0_0000_0000_0000u64.wrapping_add_signed(d));
        xs.push(h);
        xs.push(-h);
    }
    for d in 1u64..=256 {
        let u = f64::from_bits(0x3ff0_0000_0000_0000 - d);
        xs.push(u);
        xs.push(-u);
        let t = f64::from_bits(0x3c30_0000_0000_0000 + d - 1);
        xs.push(t);
        xs.push(-t);
    }
    for fma in builds() {
        selftest::set_math_fma(fma);
        for &x in &xs {
            let wa = accurate1("asin", x);
            let wc = accurate1("acos", x);
            let wt = accurate1("atan", x);
            assert_eq!(m::asin(x).to_bits(), wa.to_bits(), "asin({x:e}) fma={fma}");
            assert_eq!(m::acos(x).to_bits(), wc.to_bits(), "acos({x:e}) fma={fma}");
            assert_eq!(m::atan(x).to_bits(), wt.to_bits(), "atan({x:e}) fma={fma}");
        }
        // Inexact raised alone on interior points (both <= 0.5 and > 0.5); zero flags on exacts.
        for &x in &[0.25f64, -0.25, 0.5, -0.5, 0.75, -0.75, f64::from_bits(0x3fef_ffff_ffff_ffff)] {
            feclearexcept(FE_ALL);
            let _ = m::asin(x);
            assert_eq!(fetestexcept(FE_ALL), FE_INEXACT, "asin({x:e}) flags fma={fma}");
            feclearexcept(FE_ALL);
            let _ = m::acos(x);
            assert_eq!(fetestexcept(FE_ALL), FE_INEXACT, "acos({x:e}) flags fma={fma}");
        }
        for &x in &[0.5f64, 1.0, 2.5, -10.0] {
            feclearexcept(FE_ALL);
            let _ = m::atan(x);
            assert_eq!(fetestexcept(FE_ALL), FE_INEXACT, "atan({x:e}) flags fma={fma}");
        }
        for z in [0.0f64, -0.0] {
            feclearexcept(FE_ALL);
            assert_eq!(m::asin(z).to_bits(), z.to_bits());
            assert_eq!(fetestexcept(FE_ALL), 0, "asin({z:e}) raised flag");
            feclearexcept(FE_ALL);
            assert_eq!(m::atan(z).to_bits(), z.to_bits());
            assert_eq!(fetestexcept(FE_ALL), 0, "atan({z:e}) raised flag");
        }
        feclearexcept(FE_ALL);
        assert_eq!(m::acos(1.0).to_bits(), 0.0f64.to_bits());
        assert_eq!(fetestexcept(FE_ALL), 0, "acos(1.0) raised flag");
    }
    selftest::set_math_fma(false);
}

#[test]
fn asin_acos_r32_bin_boundaries_match_accurate_in_both_builds() {
    // Clauses: s10_3_c_0 (D-10.13). Exercises every bin center and midpoint of the 33-row ASIN_R32
    // table (both |x| <= 0.5 and half-angle |x| > 0.5) in SSE2 and FMA builds.
    let mut xs = Vec::new();
    for j in 0..=32u32 {
        let z = f64::from(j) / 64.0;
        let a_small = z.sqrt();
        let a_large = 1.0 - 2.0 * z;
        for base in [a_small, a_large] {
            if base > 0.0 && base < 1.0 {
                for d in -2i64..=2 {
                    let v = f64::from_bits(base.to_bits().wrapping_add_signed(d));
                    if v > 0.0 && v < 1.0 {
                        xs.push(v);
                        xs.push(-v);
                    }
                }
            }
        }
    }
    for fma in builds() {
        selftest::set_math_fma(fma);
        for &x in &xs {
            assert_eq!(m::asin(x).to_bits(), accurate1("asin", x).to_bits(), "asin({x:e}) fma={fma}");
            assert_eq!(m::acos(x).to_bits(), accurate1("acos", x).to_bits(), "acos({x:e}) fma={fma}");
        }
    }
    // Interior bin points with large x^2 rounding tail (zl != 0) near midpoints: verify the quick
    // phase itself answers accurately (catching dropped zl*dz derivative terms).
    for &bits in &[
        0x3fdf_70a3_d70a_3ddeu64,
        0x3fdf_70a3_d70a_3e14,
        0x3fdf_70a3_d70a_3f5f,
        0x3fdf_70a3_d70a_3f95,
        0x3fdf_70a3_d70a_4037,
    ] {
        let x = f64::from_bits(bits);
        let want_s = accurate1("asin", x).to_bits();
        let want_c = accurate1("acos", x).to_bits();
        assert_eq!(invtrig::asin_quick_only(x, f64::sqrt).map(f64::to_bits), Some(want_s), "asin({x:e}) quick sse");
        assert_eq!(invtrig::acos_quick_only(x, f64::sqrt).map(f64::to_bits), Some(want_c), "acos({x:e}) quick sse");
        for fma in builds() {
            selftest::set_math_fma(fma);
            assert_eq!(m::asin(x).to_bits(), want_s, "asin({x:e}) fma={fma}");
            assert_eq!(m::acos(x).to_bits(), want_c, "acos({x:e}) fma={fma}");
        }
    }
    selftest::set_math_fma(false);
}

#[test]
fn asin_acos_q5_and_atan_gt1_match_accurate_in_both_builds() {
    // Clauses: s10_3_c_0 (D-10.13). Verifies the direct Q5 polynomial (signed |x| <= 0.5 and
    // half-angle |x| > 0.5) and the 1-div atan_gt1_eval path (|x| > 1) against the accurate
    // paths in both SSE2 and FMA builds.
    let mut rng = Rng(0xa5a5_1234_9e37_79b9);
    let mut asin_xs = vec![
        -0.5,
        0.5,
        -f64::from_bits(0x3fdf_ffff_ffff_ffff),
        f64::from_bits(0x3fdf_ffff_ffff_ffff),
        -f64::from_bits(0x3fe0_0000_0000_0001),
        f64::from_bits(0x3fe0_0000_0000_0001),
        -0.499,
        0.499,
        -0.501,
        0.501,
        -0.999_999,
        0.999_999,
    ];
    for _ in 0..4000 {
        let u = (rng.next() >> 11) as f64 * 2f64.powi(-53);
        let x = -1.0 + 2.0 * u;
        if x.abs() < 1.0 && x.abs() >= 2f64.powi(-60) {
            asin_xs.push(x);
        }
    }
    let mut atan_xs = vec![
        1.000_000_1,
        -1.000_000_1,
        1.007_812_5,
        1.5,
        -1.5,
        10.0,
        -10.0,
        64.0,
        127.9,
        128.0,
        128.1,
        1000.0,
        -1e15,
        2f64.powi(58),
    ];
    for _ in 0..4000 {
        let x = rng.mag(0, 10);
        if x.abs() > 1.0 {
            atan_xs.push(x);
        }
    }
    let (mut as_hit, mut ac_hit, mut at_hit) = (0usize, 0usize, 0usize);
    for &x in &asin_xs {
        let (ws, wc) = (accurate1("asin", x), accurate1("acos", x));
        if let Some(v) = invtrig::asin_quick_only(x, f64::sqrt) {
            as_hit += 1;
            assert_eq!(v.to_bits(), ws.to_bits(), "asin_quick_only({x:e} = {:#x})", x.to_bits());
        }
        if let Some(v) = invtrig::acos_quick_only(x, f64::sqrt) {
            ac_hit += 1;
            assert_eq!(v.to_bits(), wc.to_bits(), "acos_quick_only({x:e} = {:#x})", x.to_bits());
        }
    }
    for &x in &atan_xs {
        let wt = accurate1("atan", x);
        if let Some(v) = invtrig::atan_nearest(x) {
            at_hit += 1;
            assert_eq!(v.to_bits(), wt.to_bits(), "atan_nearest({x:e} = {:#x})", x.to_bits());
        }
    }
    assert!(as_hit * 100 > asin_xs.len() * 98, "asin_quick_only hit {as_hit}/{}", asin_xs.len());
    assert!(ac_hit * 100 > asin_xs.len() * 98, "acos_quick_only hit {ac_hit}/{}", asin_xs.len());
    assert!(at_hit * 100 > atan_xs.len() * 99, "atan_nearest gt1 hit {at_hit}/{}", atan_xs.len());
    for fma in builds() {
        selftest::set_math_fma(fma);
        for &x in asin_xs.iter().step_by(4) {
            assert_eq!(m::asin(x).to_bits(), accurate1("asin", x).to_bits(), "asin({x:e}) fma={fma}");
            assert_eq!(m::acos(x).to_bits(), accurate1("acos", x).to_bits(), "acos({x:e}) fma={fma}");
        }
        for &x in atan_xs.iter().step_by(4) {
            assert_eq!(m::atan(x).to_bits(), accurate1("atan", x).to_bits(), "atan({x:e}) fma={fma}");
        }
    }
    selftest::set_math_fma(false);
}

#[test]
fn leaf_and_fallback_invtrig_match_accurate_across_modes_and_builds() {
    // Clauses: s10_3_c_0 (D-10.13), s10_0_f_0, s10_0_g_0. Exercises the zero-call leaf kernels
    // (`asin_leaf`, `acos_leaf`, `atan_leaf`, `atan2_leaf`) and cold fallbacks (`*_fallback`),
    // including the parallelized `asin_r_eval` (`z2d.lo * ASIN_C3H` tail) and FMA `rcpss`
    // half-angle `sqrt` residual across both SSE2 and FMA builds and all four rounding modes.
    use niji_boundary::posix::s10_math::{feclearexcept, fesetround, fetestexcept};
    const FE_ALL: i32 = 0x3d;
    const FE_INVALID: i32 = 0x01;
    const FE_INEXACT: i32 = 0x20;
    const MODES: [(i32, Rounding); 4] = [
        (0x000, Rounding::Nearest),
        (0x400, Rounding::Down),
        (0x800, Rounding::Up),
        (0xc00, Rounding::Zero),
    ];

    let mut rng = Rng(0x517c_c1b7_2722_0a95);
    let mut xs: Vec<f64> = vec![
        0.5,
        -0.5,
        f64::from_bits(0x3fdf_ffff_ffff_ffff),
        -f64::from_bits(0x3fdf_ffff_ffff_ffff),
        f64::from_bits(0x3fe0_0000_0000_0001),
        -f64::from_bits(0x3fe0_0000_0000_0001),
        f64::from_bits(0x3fef_ffff_ffff_ffff),
        -f64::from_bits(0x3fef_ffff_ffff_ffff),
        0.499_209_661_321_014_3,
        -0.499_209_661_321_014_3,
    ];
    for _ in 0..1024 {
        let u = (rng.next() >> 11) as f64 * 2f64.powi(-53);
        let x = -1.0 + 2.0 * u;
        if x.abs() >= 2f64.powi(-60) && x.abs() < 1.0 {
            xs.push(x);
        }
    }
    // Direct leaf and fallback unit checks on SSE2 build.
    let (mut as_hits, mut ac_hits) = (0usize, 0usize);
    for &x in &xs {
        let (ws, wc) = (accurate1("asin", x), accurate1("acos", x));
        if let Some(v) = invtrig::asin_leaf(x, f64::sqrt) {
            as_hits += 1;
            assert_eq!(v.to_bits(), ws.to_bits(), "asin_leaf({x:e})");
        } else if let Some(v) = invtrig::asin_fallback(x, f64::sqrt) {
            assert_eq!(v.to_bits(), ws.to_bits(), "asin_fallback({x:e})");
        }
        if let Some(v) = invtrig::acos_leaf(x, f64::sqrt) {
            ac_hits += 1;
            assert_eq!(v.to_bits(), wc.to_bits(), "acos_leaf({x:e})");
        } else if let Some(v) = invtrig::acos_fallback(x, f64::sqrt) {
            assert_eq!(v.to_bits(), wc.to_bits(), "acos_fallback({x:e})");
        }
        let wt = accurate1("atan", x);
        if let Some(v) = invtrig::atan_leaf(x) {
            assert_eq!(v.to_bits(), wt.to_bits(), "atan_leaf({x:e})");
        }
        if let Some(v) = invtrig::atan_fallback(x) {
            assert_eq!(v.to_bits(), wt.to_bits(), "atan_fallback({x:e})");
        }
    }
    assert!(as_hits * 100 > xs.len() * 98, "asin_leaf hit {as_hits}/{}", xs.len());
    assert!(ac_hits * 100 > xs.len() * 98, "acos_leaf hit {ac_hits}/{}", xs.len());

    // Quadrant sweep for atan2_leaf and atan2_fallback.
    for &(y, x) in &[(0.3, 0.7), (1.7, -0.4), (-2.5, -0.9), (-0.2, 3.1), (1.0, 1.0)] {
        let want = accurate2("atan2", y, x).to_bits();
        if let Some(v) = invtrig::atan2_leaf(y, x) {
            assert_eq!(v.to_bits(), want, "atan2_leaf({y}, {x})");
        }
        if let Some(v) = invtrig::atan2_fallback(y, x) {
            assert_eq!(v.to_bits(), want, "atan2_fallback({y}, {x})");
        }
    }

    // Exported entries in both SSE2 and FMA builds across all 4 rounding modes and domain errors.
    for fma in builds() {
        selftest::set_math_fma(fma);
        for (rc, mode) in MODES {
            let sample = &xs[..64];
            let wants_s: Vec<u64> = sample.iter().map(|&x| trig::asin::<f64>(x, mode).0.to_bits()).collect();
            let wants_c: Vec<u64> = sample.iter().map(|&x| trig::acos::<f64>(x, mode).0.to_bits()).collect();
            let wants_t: Vec<u64> = sample.iter().map(|&x| trig::atan::<f64>(x, mode).0.to_bits()).collect();
            assert_eq!(fesetround(rc), 0);
            let got_s: Vec<u64> = sample.iter().map(|&x| m::asin(x).to_bits()).collect();
            let got_c: Vec<u64> = sample.iter().map(|&x| m::acos(x).to_bits()).collect();
            let got_t: Vec<u64> = sample.iter().map(|&x| m::atan(x).to_bits()).collect();
            assert_eq!(fesetround(0), 0);
            for (i, &x) in sample.iter().enumerate() {
                assert_eq!(got_s[i], wants_s[i], "asin({x:e}) {mode:?} fma={fma}");
                assert_eq!(got_c[i], wants_c[i], "acos({x:e}) {mode:?} fma={fma}");
                assert_eq!(got_t[i], wants_t[i], "atan({x:e}) {mode:?} fma={fma}");
            }
        }
        // Domain error: |x| > 1 sets FE_INVALID + EDOM (33) without leaking FE_INEXACT.
        for bad in [1.5f64, -1.5] {
            niji_boundary::errno::set_raw(0);
            feclearexcept(FE_ALL);
            assert!(m::asin(bad).is_nan(), "asin({bad}) fma={fma}");
            assert_eq!(fetestexcept(FE_ALL), FE_INVALID, "asin({bad}) flags fma={fma}");
            assert_eq!(niji_boundary::errno::get(), 33, "asin({bad}) errno fma={fma}");

            niji_boundary::errno::set_raw(0);
            feclearexcept(FE_ALL);
            assert!(m::acos(bad).is_nan(), "acos({bad}) fma={fma}");
            assert_eq!(fetestexcept(FE_ALL), FE_INVALID, "acos({bad}) flags fma={fma}");
            assert_eq!(niji_boundary::errno::get(), 33, "acos({bad}) errno fma={fma}");
        }
        // Interior half-angle point raises FE_INEXACT alone.
        feclearexcept(FE_ALL);
        let _ = m::acos(0.999_999);
        assert_eq!(fetestexcept(FE_ALL), FE_INEXACT, "acos(0.999999) flags fma={fma}");
    }
    selftest::set_math_fma(false);
}

#[test]
fn asin_j64_table_nodes_and_hypot_unscaled_divfree_match_mp_and_exact() {
    // Clauses: s10_3_c_0 (D-10.13, D-10.104). Checks every ASIN_J64 node j/64 and midpoint
    // (j ± 0.5)/64 against multiprecision mp::asin/acos, and exercises hypot_nearest across the
    // unscaled [2^-123, 2^123) and scaled exponent bands plus exact Pythagorean triples.
    use niji_math::mp::{self, Mp};
    for j in 0..=32u32 {
        let c = f64::from(j) / 64.0;
        for delta in [-0.499 / 64.0, 0.0, 0.499 / 64.0] {
            let t = c + delta;
            if t <= 2f64.powi(-60) || t > 0.5 {
                continue;
            }
            for x in [t, -t, 1.0 - 2.0 * t * t, -(1.0 - 2.0 * t * t)] {
                if x.abs() >= 1.0 || x.abs() < 2f64.powi(-60) {
                    continue;
                }
                let ws: f64 = mp::round::<f64>(mp::asin(Mp::from_f64(x)), Rounding::Nearest).0;
                let wc: f64 = mp::round::<f64>(mp::acos(Mp::from_f64(x)), Rounding::Nearest).0;
                if let Some(v) = invtrig::asin_quick_only(x, f64::sqrt) {
                    assert_eq!(v.to_bits(), ws.to_bits(), "asin_quick_only({x:e}) node {j}");
                }
                if let Some(v) = invtrig::acos_quick_only(x, f64::sqrt) {
                    assert_eq!(v.to_bits(), wc.to_bits(), "acos_quick_only({x:e}) node {j}");
                }
                for fma in builds() {
                    selftest::set_math_fma(fma);
                    assert_eq!(m::asin(x).to_bits(), ws.to_bits(), "asin({x:e}) fma={fma}");
                    assert_eq!(m::acos(x).to_bits(), wc.to_bits(), "acos({x:e}) fma={fma}");
                }
            }
        }
    }
    // hypot_nearest unscaled band boundaries (ea = 899, 900, 1145, 1146) and exact triples.
    for e in [-124i32, -123, -10, 0, 52, 122, 123, 300] {
        let s = 2f64.powi(e);
        for (p, q) in [(1.125, 1.375), (1.999_999, 1.999_998), (3.0, 4.0)] {
            let (a, b) = (p * s, q * s);
            let want = accurate2("hypot", a, b);
            if p == 3.0 {
                assert_eq!(invtrig::hypot_nearest(a, b, f64::sqrt), None, "exact hypot({a:e}, {b:e})");
            } else if let Some(v) = invtrig::hypot_nearest(a, b, f64::sqrt) {
                assert_eq!(v.to_bits(), want.to_bits(), "hypot_nearest({a:e}, {b:e})");
            }
            for fma in builds() {
                selftest::set_math_fma(fma);
                assert_eq!(m::hypot(a, b).to_bits(), want.to_bits(), "hypot({a:e}, {b:e}) fma={fma}");
            }
        }
    }
    selftest::set_math_fma(false);
}
