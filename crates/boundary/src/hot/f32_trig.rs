//! Boundary wrappers for the `float` sin, cos, tan, sincos family (add new wrappers here, not
//! in `hot/mod.rs`).

use super::fpregs::widen;

/// The `float` sin fast path with its `double` operand converted inline by [`widen`], one
/// `cvtss2sd` in place (D-10.79; niji-math forbids `unsafe` and so cannot
/// pin the conversion's register: its own operand is built from the bits, six instructions). The
/// conversion is exact on the core's range, so the result is the same `float`.
#[inline(always)]
pub(crate) fn sinf_nearest(x: f32) -> Option<f32> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::fast32::trig_fused::sin_nearest_widen(x, widen) };
    }
    niji_math::fast32::sin_nearest_widen(x, widen)
}

/// [`sinf_nearest`] for cos.
#[inline(always)]
pub(crate) fn cosf_nearest(x: f32) -> Option<f32> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::fast32::trig_fused::cos_nearest_widen(x, widen) };
    }
    niji_math::fast32::cos_nearest_widen(x, widen)
}

/// [`sinf_nearest`] for sincos: both results from one reduction (D-10.89).
#[inline(always)]
pub(crate) fn sincosf_nearest(x: f32) -> Option<(f32, f32)> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::fast32::trig_fused::sincos_nearest_widen(x, widen) };
    }
    niji_math::fast32::sincos_nearest_widen(x, widen)
}

/// [`sinf_nearest`] for tan.
#[inline(always)]
pub(crate) fn tanf_nearest(x: f32) -> Option<f32> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::fast32::trig_fused::tan_nearest_widen(x, widen) };
    }
    niji_math::fast32::tan_nearest_widen(x, widen)
}

/// The `float` sin fast path in the caller's directed rounding direction (`mode` is never round
/// to nearest): runs in place on the caller's MXCSR with inline [`widen`].
#[inline(always)]
pub(crate) fn sinf_directed(x: f32, mode: niji_math::Rounding) -> Option<f32> {
    if matches!(mode, niji_math::Rounding::Up) { sinf_directed_in::<true>(x) } else { sinf_directed_in::<false>(x) }
}

#[inline(always)]
fn sinf_directed_in<const UP: bool>(x: f32) -> Option<f32> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::fast32::trig_fused::sin_directed_widen::<UP>(x, widen) };
    }
    niji_math::fast32::sin_directed_widen::<UP>(x, widen)
}

/// [`sinf_directed`] for cos.
#[inline(always)]
pub(crate) fn cosf_directed(x: f32, mode: niji_math::Rounding) -> Option<f32> {
    if matches!(mode, niji_math::Rounding::Up) { cosf_directed_in::<true>(x) } else { cosf_directed_in::<false>(x) }
}

#[inline(always)]
fn cosf_directed_in<const UP: bool>(x: f32) -> Option<f32> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::fast32::trig_fused::cos_directed_widen::<UP>(x, widen) };
    }
    niji_math::fast32::cos_directed_widen::<UP>(x, widen)
}

/// [`sinf_directed`] for tan.
#[inline(always)]
pub(crate) fn tanf_directed(x: f32, mode: niji_math::Rounding) -> Option<f32> {
    if matches!(mode, niji_math::Rounding::Up) { tanf_directed_in::<true>(x) } else { tanf_directed_in::<false>(x) }
}

#[inline(always)]
fn tanf_directed_in<const UP: bool>(x: f32) -> Option<f32> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::fast32::trig_fused::tan_directed_widen::<UP>(x, widen) };
    }
    niji_math::fast32::tan_directed_widen::<UP>(x, widen)
}
