//! Boundary wrappers for the `float` sin, cos, tan, sincos family (leaf FMA tail-call dispatch).

use super::fpregs::widen;
use niji_math::fast32::{self as f32m, trig_fused as tf};
use niji_math::real::Real;

macro_rules! fma_trig32_onepass {
    ($($entry:ident, $fma:ident, $fma_miss:ident, $sse_miss:ident =>
        $fma_leaf:path, $fma_large:path, $sse_leaf:path, $sse_large:path, $slow:path;)+
    ) => {$(
        #[inline(always)]
        pub(crate) fn $entry(x: f32) -> f32 {
            if crate::dispatch::fma() {
                // UNSAFE(hot-kernel) SAFETY: dispatch::fma() holds only when CPU has FMA and OS saves AVX.
                #[allow(unsafe_code)]
                return unsafe { $fma(x) };
            }
            if let Some(v) = $sse_leaf(x, widen) {
                return v;
            }
            $sse_miss(x)
        }

        #[target_feature(enable = "fma")]
        fn $fma(x: f32) -> f32 {
            if let Some(v) = $fma_leaf(x, widen) {
                return v;
            }
            $fma_miss(x)
        }

        #[target_feature(enable = "fma")]
        #[cold]
        #[inline(never)]
        fn $fma_miss(x: f32) -> f32 {
            if let Some(v) = $fma_large(x) {
                return v;
            }
            crate::mathret::elem32_onepass_cold(x, $slow)
        }

        #[cold]
        #[inline(never)]
        fn $sse_miss(x: f32) -> f32 {
            if let Some(v) = $sse_large(x) {
                return v;
            }
            crate::mathret::elem32_onepass_cold(x, $slow)
        }
    )+};
}

fma_trig32_onepass! {
    sinf_entry, sinf_fma, sinf_fma_miss, sinf_sse_miss =>
        tf::sin_onepass_leaf, tf::sin_onepass_large, f32m::sin_onepass_leaf, f32m::sin_onepass_large, Real::sin;
    cosf_entry, cosf_fma, cosf_fma_miss, cosf_sse_miss =>
        tf::cos_onepass_leaf, tf::cos_onepass_large, f32m::cos_onepass_leaf, f32m::cos_onepass_large, Real::cos;
}

fma_elem_entry! { dir_1_widen;
    tanf_entry, tanf_fma, tanf_fma_miss, tanf_fma_dir, tanf_sse_miss (x: f32) -> f32 =>
        tf::tan_nearest_leaf(x, widen), tf::tan_nearest_large(x), tf::tan_directed_widen,
        f32m::tan_nearest_leaf(x, widen), f32m::tan_nearest_large(x), f32m::tan_directed_widen, widen, Real::tan;
}

fma_sincos_entry! {
    sincosf_entry, sincosf_fma, sincosf_fma_miss, sincosf_sse_miss (x: f32);
    fma_leaf = tf::sincos_nearest_leaf(x, widen); fma_fb = tf::sincos_nearest_large(x);
    sse_leaf = f32m::sincos_nearest_leaf(x, widen); sse_fb = f32m::sincos_nearest_large(x);
    slow = Real::sincos;
}

/// Selftest helpers for `sinf`, `cosf`, `tanf` directed quick phases.
#[cfg(feature = "selftest")]
macro_rules! trig32_directed {
    ($($name:ident, $helper:ident = $dir:ident;)+) => {$(
        pub(crate) fn $name(x: f32, mode: niji_math::Rounding) -> Option<f32> {
            if matches!(mode, niji_math::Rounding::Up) { $helper::<true>(x) } else { $helper::<false>(x) }
        }

        fn $helper<const UP: bool>(x: f32) -> Option<f32> {
            if crate::dispatch::fma() {
                // UNSAFE(hot-kernel) SAFETY: dispatch::fma() holds only when CPU has FMA and OS saves AVX.
                #[allow(unsafe_code)]
                return unsafe { tf::$dir::<UP>(x, widen) };
            }
            f32m::$dir::<UP>(x, widen)
        }
    )+};
}

#[cfg(feature = "selftest")]
trig32_directed! {
    sinf_directed, sinf_directed_in = sin_directed_widen;
    cosf_directed, cosf_directed_in = cos_directed_widen;
    tanf_directed, tanf_directed_in = tan_directed_widen;
}
