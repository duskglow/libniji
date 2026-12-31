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
            crate::mathret::elem32_miss(x, $slow)
        }

        #[cold]
        #[inline(never)]
        fn $sse_miss(x: f32) -> f32 {
            if let Some(v) = $sse_large(x) {
                return v;
            }
            crate::mathret::elem32_miss(x, $slow)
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

/// Leaf FMA-dispatched MXCSR-free one-pass `sincosf` entry: validates output pointers first,
/// runs zero-call Cody–Waite one-pass leaf without `stmxcsr`, and falls back to Payne–Hanek /
/// `mret::sincos` out of line.
#[inline(always)]
pub(crate) fn sincosf_entry(x: f32, s: *mut f32, c: *mut f32) {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: dispatch::fma() holds only when CPU has FMA and OS saves AVX.
        #[allow(unsafe_code)]
        return unsafe { sincosf_fma(x, s, c) };
    }
    let (s, c) = crate::hot::check_sincos_ptrs(s, c);
    if let Some((sv, cv)) = f32m::sincos_onepass_leaf(x, widen) {
        return crate::hot::write_sincos_ptrs(s, c, sv, cv);
    }
    sincosf_sse_miss(x, s, c);
}

#[target_feature(enable = "fma")]
fn sincosf_fma(x: f32, s: *mut f32, c: *mut f32) {
    let (s, c) = crate::hot::check_sincos_ptrs(s, c);
    if let Some((sv, cv)) = tf::sincos_onepass_leaf(x, widen) {
        return crate::hot::write_sincos_ptrs(s, c, sv, cv);
    }
    sincosf_fma_miss(x, s, c);
}

#[target_feature(enable = "fma")]
#[cold]
#[inline(never)]
fn sincosf_fma_miss(x: f32, s: *mut f32, c: *mut f32) {
    if let Some((sv, cv)) = tf::sincos_onepass_large(x) {
        return crate::hot::write_sincos_ptrs(s, c, sv, cv);
    }
    crate::mathret::sincos(x, crate::mathret::Unit::Sse, Real::sincos, s, c);
}

#[cold]
#[inline(never)]
fn sincosf_sse_miss(x: f32, s: *mut f32, c: *mut f32) {
    if let Some((sv, cv)) = f32m::sincos_onepass_large(x) {
        return crate::hot::write_sincos_ptrs(s, c, sv, cv);
    }
    crate::mathret::sincos(x, crate::mathret::Unit::Sse, Real::sincos, s, c);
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
