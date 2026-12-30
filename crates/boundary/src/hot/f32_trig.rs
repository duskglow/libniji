//! Boundary wrappers for the `float` sin, cos, tan, sincos family (add new wrappers here, not
//! in `hot/mod.rs`).

use super::fpregs::widen;

/// MXCSR-free one-pass `sinf` in the build chosen at startup (SSE2 or FMA) with inline [`widen`].
// TIER(niji_math::trig::sin): MXCSR-free FMA-dispatched f32 sinf entry; cbench_libm sinf
#[inline(always)]
pub(crate) fn sinf_onepass(x: f32) -> Option<f32> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::fast32::trig_fused::sin_onepass_widen(x, widen) };
    }
    niji_math::fast32::sin_onepass_widen(x, widen)
}

/// MXCSR-free one-pass `cosf` in the build chosen at startup (SSE2 or FMA) with inline [`widen`].
// TIER(niji_math::trig::cos): MXCSR-free FMA-dispatched f32 cosf entry; cbench_libm cosf
#[inline(always)]
pub(crate) fn cosf_onepass(x: f32) -> Option<f32> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::fast32::trig_fused::cos_onepass_widen(x, widen) };
    }
    niji_math::fast32::cos_onepass_widen(x, widen)
}

/// The `float` sincos fast path with inline [`widen`]: both results from one reduction (D-10.89).
#[inline(always)]
pub(crate) fn sincosf_nearest(x: f32) -> Option<(f32, f32)> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::fast32::trig_fused::sincos_nearest_widen(x, widen) };
    }
    niji_math::fast32::sincos_nearest_widen(x, widen)
}

/// The `float` tan fast path with inline [`widen`] (D-10.79).
#[inline(always)]
pub(crate) fn tanf_nearest(x: f32) -> Option<f32> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::fast32::trig_fused::tan_nearest_widen(x, widen) };
    }
    niji_math::fast32::tan_nearest_widen(x, widen)
}

/// The `float` sin fast path in the caller's directed rounding direction (`selftest` entry).
#[cfg(feature = "selftest")]
#[inline(always)]
pub(crate) fn sinf_directed(x: f32, mode: niji_math::Rounding) -> Option<f32> {
    if matches!(mode, niji_math::Rounding::Up) { sinf_directed_in::<true>(x) } else { sinf_directed_in::<false>(x) }
}

#[cfg(feature = "selftest")]
#[inline(always)]
fn sinf_directed_in<const UP: bool>(x: f32) -> Option<f32> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::fast32::trig_fused::sin_directed_widen::<UP>(x, widen) };
    }
    niji_math::fast32::sin_directed_widen::<UP>(x, widen)
}

/// [`sinf_directed`] for cos (`selftest` entry).
#[cfg(feature = "selftest")]
#[inline(always)]
pub(crate) fn cosf_directed(x: f32, mode: niji_math::Rounding) -> Option<f32> {
    if matches!(mode, niji_math::Rounding::Up) { cosf_directed_in::<true>(x) } else { cosf_directed_in::<false>(x) }
}

#[cfg(feature = "selftest")]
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
