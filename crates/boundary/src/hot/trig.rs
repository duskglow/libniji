//! The `double` sin, cos, tan, sincos family's boundary wrappers.

use niji_math::real::Real;
use niji_math::trig::quick::{fused, plain};

fma_elem_entry! { dir_1;
    sin_entry, sin_fma, sin_fma_miss, sin_fma_dir, sin_sse_miss (x: f64) -> f64 =>
        fused::sin_leaf(x), fused::sin_fallback(x), fused::sin_directed,
        plain::sin_leaf(x), plain::sin_fallback(x), plain::sin_directed, Real::sin;
    cos_entry, cos_fma, cos_fma_miss, cos_fma_dir, cos_sse_miss (x: f64) -> f64 =>
        fused::cos_leaf(x), fused::cos_fallback(x), fused::cos_directed,
        plain::cos_leaf(x), plain::cos_fallback(x), plain::cos_directed, Real::cos;
    tan_entry, tan_fma, tan_fma_miss, tan_fma_dir, tan_sse_miss (x: f64) -> f64 =>
        fused::tan_leaf(x), fused::tan_fallback(x), fused::tan_directed,
        plain::tan_leaf(x), plain::tan_fallback(x), plain::tan_directed, Real::tan;
}

fma_sincos_entry! {
    sincos_entry, sincos_fma, sincos_fma_miss, sincos_sse_miss (x: f64);
    fma_leaf = fused::sincos_leaf(x); fma_fb = fused::sincos_fallback(x);
    sse_leaf = plain::sincos_leaf(x); sse_fb = plain::sincos_fallback(x);
    slow = Real::sincos;
}

/// Selftest helpers for `sin`, `cos`, `tan` directed quick phases.
#[cfg(feature = "selftest")]
macro_rules! trig_directed {
    ($($name:ident, $helper:ident = $dir:ident;)+) => {$(
        pub(crate) fn $name(x: f64, mode: niji_math::Rounding) -> Option<f64> {
            if matches!(mode, niji_math::Rounding::Up) { $helper::<true>(x) } else { $helper::<false>(x) }
        }

        fn $helper<const UP: bool>(x: f64) -> Option<f64> {
            if crate::dispatch::fma() {
                // UNSAFE(hot-kernel) SAFETY: dispatch::fma() holds only when CPU has FMA and OS saves AVX.
                #[allow(unsafe_code)]
                return unsafe { fused::$dir::<UP>(x) };
            }
            plain::$dir::<UP>(x)
        }
    )+};
}

#[cfg(feature = "selftest")]
trig_directed! {
    sin_directed, sin_directed_in = sin_directed;
    cos_directed, cos_directed_in = cos_directed;
    tan_directed, tan_directed_in = tan_directed;
}

/// Selftest helper: `sin`, `cos`, `tan` quick phase alone (`which` 0 sin, 1 cos, else tan).
// TIER(trig::sin): selftest dispatch for sin/cos/tan Tier-1 quick phase (D-10.51, D-10.61).
#[cfg(feature = "selftest")]
pub(crate) fn trig_quick(which: u8, x: f64) -> Option<f64> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: each arm calls one FMA build kernel.
        #[allow(unsafe_code)]
        return match which {
            // UNSAFE(hot-kernel) SAFETY: dispatch::fma() verified.
            0 => unsafe { fused::sin_quick(x) },
            // UNSAFE(hot-kernel) SAFETY: dispatch::fma() verified.
            1 => unsafe { fused::cos_quick(x) },
            // UNSAFE(hot-kernel) SAFETY: dispatch::fma() verified.
            _ => unsafe { fused::tan_quick(x) },
        };
    }
    match which {
        0 => plain::sin_quick(x),
        1 => plain::cos_quick(x),
        _ => plain::tan_quick(x),
    }
}

/// Selftest helper: `sincos` quick phase alone.
// TIER(trig::sincos): selftest entry dispatching sincos Tier-1 quick phase (SSE2/FMA).
#[cfg(feature = "selftest")]
pub(crate) fn sincos_quick(x: f64) -> Option<(f64, f64)> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: dispatch::fma() verified.
        #[allow(unsafe_code)]
        return unsafe { fused::sincos_quick(x) };
    }
    plain::sincos_quick(x)
}

/// The `double` `cexp` quick tier (D-10.53) in its build chosen at startup: both parts or `None`.
#[inline(always)]
pub(crate) fn cexp_nearest(x: f64, y: f64) -> Option<(f64, f64)> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: dispatch::fma() holds only when CPU has FMA and OS saves AVX.
        #[allow(unsafe_code)]
        return unsafe { niji_math::complex_fast::fused::cexp_nearest(x, y) };
    }
    niji_math::complex_fast::cexp_nearest(x, y)
}

/// The `double` `cpow` quick tier in its build chosen at startup: both parts or `None`.
#[inline(always)]
pub(crate) fn cpow_nearest(x: f64, y: f64, c: f64, d: f64) -> Option<(f64, f64)> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: dispatch::fma() holds only when CPU has FMA and OS saves AVX.
        #[allow(unsafe_code)]
        return unsafe { niji_math::complex_fast::pow::fused::cpow_nearest(x, y, c, d) };
    }
    niji_math::complex_fast::pow::cpow_nearest(x, y, c, d)
}
