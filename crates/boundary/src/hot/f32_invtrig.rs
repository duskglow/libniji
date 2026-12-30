//! Boundary wrappers for the `float` asin, acos, atan, atan2, hypot family (add new wrappers
//! here, not in `hot/mod.rs`).

use super::sqrtsd;

/// `asinf`'s one-pass fast path (D-10.82) with its square root issued inline by
/// [`sqrtsd`] (niji-math forbids `unsafe` and so cannot issue it). `sqrtsd` rounds in the
/// caller's direction (the kernel's bound allows it) and writes its whole register.
// TIER(niji_math::invtrig::asin): inline sqrtsd one-pass f32 asin fast path (D-10.82).
#[inline(always)]
pub(crate) fn asinf_onepass(x: f32) -> Option<f32> {
    niji_math::fast32::asin_onepass_any(x, sqrtsd)
}

/// [`asinf_onepass`] for acos.
// TIER(niji_math::invtrig::acos): inline sqrtsd one-pass f32 acos fast path (D-10.82).
#[inline(always)]
pub(crate) fn acosf_onepass(x: f32) -> Option<f32> {
    niji_math::fast32::acos_onepass_any(x, sqrtsd)
}

/// MXCSR-free one-pass `hypotf` on the hardware `f64` square root: gates normal finite operands on
/// their bits before any FP op (immune to DAZ and sNaN), widens via full-register integer bit move
/// (no `cvtss2sd` partial-reg merge), and declines overflowing or exact-midpoint double roots.
/// Exact Pythagorean roots raise zero flags; inexact in-range roots raise `FE_INEXACT` alone; all
/// outputs exceed `FLT_MIN` (immune to FTZ).
// TIER(niji_math::pow::hypot): MXCSR-free f64 sqrtsd one-pass f32 hypot; cbench_libm hypotf
#[inline(always)]
pub(crate) fn hypotf_onepass(x: f32, y: f32) -> Option<f32> {
    const MAX_BITS: u64 = 0x47ef_ffff_e000_0000; // f64::from(f32::MAX)
    let xa = x.to_bits() & 0x7fff_ffff;
    let ya = y.to_bits() & 0x7fff_ffff;
    if xa.wrapping_sub(0x0080_0000) >= 0x7f00_0000 || ya.wrapping_sub(0x0080_0000) >= 0x7f00_0000 {
        return None;
    }
    let a = f64::from_bits((u64::from(xa) << 29).wrapping_add(896 << 52));
    let b = f64::from_bits((u64::from(ya) << 29).wrapping_add(896 << 52));
    let r = sqrtsd(a * a + b * b);
    let rb = r.to_bits();
    if rb > MAX_BITS || (rb & ((1 << 29) - 1)) == (1 << 28) {
        return None;
    }
    #[allow(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "hardware cvtsd2ss rounds r in the caller's MXCSR direction"
    )]
    Some(r as f32)
}

#[cfg(test)]
mod tests {
    use super::hypotf_onepass;
    use niji_math::status::Rounding;

    /// s10_0_f_0, s10_3_c_0: MXCSR-free `hypotf_onepass` matches `pow::hypot` on normal finite
    /// operands, preserves exact Pythagorean triples, and declines midpoints, overflow, zeros,
    /// subnormals, infinities, and NaNs.
    #[test]
    fn hypotf_onepass_matches_accurate_and_declines_edges() {
        for &(x, y, want) in &[(3.0f32, 4.0f32, 5.0f32), (-5.0, 12.0, 13.0), (8.0, -15.0, 17.0)] {
            assert_eq!(hypotf_onepass(x, y).map(f32::to_bits), Some(want.to_bits()));
        }
        // Exact-midpoint double roots must decline so ties-to-even is settled exactly.
        for &(xb, yb) in &[
            (0x3f80_0072u32, 0x39b5_0544u32),
            (0x3f80_0083, 0x39b5_0550),
            (0x3f80_01fe, 0x39b5_065c),
            (0x3f80_0261, 0x39b5_06a2),
        ] {
            let (x, y) = (f32::from_bits(xb), f32::from_bits(yb));
            assert_eq!(hypotf_onepass(x, y), None, "midpoint ({xb:#x}, {yb:#x}) must decline");
        }
        for &(x, y) in &[
            (0.0f32, 1.0f32),
            (f32::from_bits(1), 1.0),
            (f32::MAX, f32::MAX),
            (f32::INFINITY, 1.0),
            (f32::NAN, 1.0),
        ] {
            assert_eq!(hypotf_onepass(x, y), None, "edge ({x:e}, {y:e}) must decline");
        }
        let mut s = 0x9e37_79b9_7f4a_7c15u64;
        let mut hits = 0u32;
        for _ in 0..2000u32 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let lo = u32::try_from(s & 0x0fff_ffff).unwrap_or(0);
            let hi = u32::try_from((s >> 32) & 0x0fff_ffff).unwrap_or(0);
            let a = f32::from_bits(0x3f00_0000u32.wrapping_add(lo));
            let b = f32::from_bits(0x3f00_0000u32.wrapping_add(hi));
            if let Some(got) = hypotf_onepass(a, b) {
                hits = hits.wrapping_add(1);
                let want = niji_math::pow::hypot(a, b, Rounding::Nearest).0;
                assert_eq!(got.to_bits(), want.to_bits(), "hypotf_onepass({a:e}, {b:e})");
            }
        }
        assert!(hits > 1990, "hypotf_onepass answered only {hits} of 2000");
    }
}
