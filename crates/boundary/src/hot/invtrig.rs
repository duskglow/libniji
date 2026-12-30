//! The `double` inverse-trigonometric and `hypot` family's boundary wrappers.

use super::{sqrtsd, sqrtsd_sse};
use niji_math::invtrig as it;
use niji_math::real::Real;

fma_elem_entry! { tier2_1;
    atan_entry, atan_fma, atan_fma_miss, atan_sse_miss (x: f64) -> f64 =>
        it::fused::atan_leaf(x), it::fused::atan_fallback(x), it::atan_leaf(x), it::atan_fallback(x), Real::atan;
    asin_entry, asin_fma, asin_fma_miss, asin_sse_miss (x: f64) -> f64 =>
        it::fused::asin_leaf(x, sqrtsd), it::fused::asin_fallback(x, sqrtsd),
        it::asin_leaf(x, sqrtsd_sse), it::asin_fallback(x, sqrtsd_sse), Real::asin;
    acos_entry, acos_fma, acos_fma_miss, acos_sse_miss (x: f64) -> f64 =>
        it::fused::acos_leaf(x, sqrtsd), it::fused::acos_fallback(x, sqrtsd),
        it::acos_leaf(x, sqrtsd_sse), it::acos_fallback(x, sqrtsd_sse), Real::acos;
}

fma_elem_entry! { tier2_2;
    atan2_entry, atan2_fma, atan2_fma_miss, atan2_sse_miss (y: f64, x: f64) -> f64 =>
        it::fused::atan2_leaf(y, x), it::fused::atan2_fallback(y, x),
        it::atan2_leaf(y, x), it::atan2_fallback(y, x), |(y, x), m| Real::atan2(y, x, m);
}

fma_elem_entry! { tier1_2;
    hypot_entry, hypot_fma (x: f64, y: f64) -> f64 =>
        it::fused::hypot_nearest(x, y, sqrtsd), it::hypot_nearest(x, y, sqrtsd_sse),
        |(x, y), m| hypot_rounded(x, y, m).unwrap_or_else(|| niji_math::pow::hypot_exact(x, y, m));
}

/// `niji_math::invtrig::hypot_rounded` (the `double` `hypot` kernel in every direction, D-10.104)
/// on the hardware root ([`super::Hw`]), in the build chosen at startup (the two builds agree bit
/// for bit). Runs in the default MXCSR, as the kernel requires.
#[inline(always)]
pub(crate) fn hypot_rounded(
    x: f64,
    y: f64,
    mode: niji_math::status::Rounding,
) -> Option<(f64, niji_math::status::Status)> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: dispatch::fma() holds only when CPU has FMA and OS saves AVX.
        #[allow(unsafe_code)]
        return unsafe { it::fused::hypot_rounded::<super::Hw>(x, y, mode) };
    }
    it::hypot_rounded::<super::Hw>(x, y, mode)
}

/// The `double` `csqrt` quick tier (D-10.74) with the hardware root in the build chosen at
/// startup: both parts or `None`.
#[inline(always)]
pub(crate) fn csqrt_nearest(x: f64, y: f64) -> Option<(f64, f64)> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: dispatch::fma() holds only when CPU has FMA and OS saves AVX.
        #[allow(unsafe_code)]
        return unsafe { niji_math::complex_fast::fused::csqrt_nearest(x, y, sqrtsd) };
    }
    niji_math::complex_fast::csqrt_nearest(x, y, sqrtsd)
}

/// The `float` `csqrtf` quick tier (D-10.74) with the hardware root.
#[inline(always)]
pub(crate) fn csqrtf_nearest(x: f32, y: f32) -> Option<(f32, f32)> {
    niji_math::fast32::csqrtf_nearest(x, y, sqrtsd)
}
