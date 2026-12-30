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

/// `hypotf`'s MXCSR-free one-pass fast path with its square root issued inline by [`sqrtsd`].
// TIER(niji_math::pow::hypot): inline sqrtsd one-pass f32 hypot fast path; cbench_libm hypotf
#[inline(always)]
pub(crate) fn hypotf_onepass(x: f32, y: f32) -> Option<f32> {
    niji_math::fast32::hypot_onepass_any(x, y, sqrtsd)
}
