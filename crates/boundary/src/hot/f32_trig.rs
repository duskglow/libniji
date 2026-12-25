//! Boundary wrappers for the `float` sin, cos, tan, sincos family (add new wrappers here, not
//! in `hot/mod.rs`).

use super::fpregs::widen;

/// The `float` sin fast path with its `double` operand converted inline by [`widen`], one
/// `cvtss2sd` in place (D-10.79; niji-math forbids `unsafe` and so cannot
/// pin the conversion's register: its own operand is built from the bits, six instructions). The
/// conversion is exact on the core's range, so the result is the same `float`.
#[inline(always)]
pub(crate) fn sinf_nearest(x: f32) -> Option<f32> {
    niji_math::fast32::sin_nearest_widen(x, widen)
}

/// [`sinf_nearest`] for cos.
#[inline(always)]
pub(crate) fn cosf_nearest(x: f32) -> Option<f32> {
    niji_math::fast32::cos_nearest_widen(x, widen)
}

/// [`sinf_nearest`] for sincos: both results from one reduction (D-10.89).
#[inline(always)]
pub(crate) fn sincosf_nearest(x: f32) -> Option<(f32, f32)> {
    niji_math::fast32::sincos_nearest_widen(x, widen)
}

/// [`sinf_nearest`] for tan.
#[inline(always)]
pub(crate) fn tanf_nearest(x: f32) -> Option<f32> {
    niji_math::fast32::tan_nearest_widen(x, widen)
}

/// The `float` sin fast path in the caller's directed rounding direction (`mode` is never round
/// to nearest): runs in place on the caller's MXCSR with inline [`widen`].
#[inline(always)]
pub(crate) fn sinf_directed(x: f32, mode: niji_math::Rounding) -> Option<f32> {
    if matches!(mode, niji_math::Rounding::Up) {
        niji_math::fast32::sin_directed_widen::<true>(x, widen)
    } else {
        niji_math::fast32::sin_directed_widen::<false>(x, widen)
    }
}

/// [`sinf_directed`] for cos.
#[inline(always)]
pub(crate) fn cosf_directed(x: f32, mode: niji_math::Rounding) -> Option<f32> {
    if matches!(mode, niji_math::Rounding::Up) {
        niji_math::fast32::cos_directed_widen::<true>(x, widen)
    } else {
        niji_math::fast32::cos_directed_widen::<false>(x, widen)
    }
}

/// [`sinf_directed`] for tan.
#[inline(always)]
pub(crate) fn tanf_directed(x: f32, mode: niji_math::Rounding) -> Option<f32> {
    if matches!(mode, niji_math::Rounding::Up) {
        niji_math::fast32::tan_directed_widen::<true>(x, widen)
    } else {
        niji_math::fast32::tan_directed_widen::<false>(x, widen)
    }
}
