//! The `double` sin, cos, tan, sincos family's boundary wrappers.

/// The `double` `sin`, `cos` and `tan` fast paths in their build chosen at startup (as
/// [`exp_nearest`](super::exp_nearest)): the quick phase (D-10.51), then tier 2;
/// both builds are correctly rounded wherever they answer.
macro_rules! trig_nearest {
    ($($name:ident = $tiered:ident;)+) => {$(
        #[doc = concat!("`niji_math::trig::quick::plain::", stringify!($tiered), "` in the build chosen at startup.")]
        #[inline(always)]
        pub(crate) fn $name(x: f64) -> Option<f64> {
            if crate::dispatch::fma() {
                // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
                #[allow(unsafe_code)]
                return unsafe { niji_math::trig::quick::fused::$tiered(x) };
            }
            niji_math::trig::quick::plain::$tiered(x)
        }
    )+};
}

trig_nearest! {
    sin_nearest = sin_tiered;
    cos_nearest = cos_tiered;
    tan_nearest = tan_tiered;
}

/// The `double` `sin`, `cos` and `tan` quick phases in the caller's directed rounding direction
/// and startup build (as [`exp_directed`](super::exp_directed)): `mode` is never round to nearest.
macro_rules! trig_directed {
    ($($name:ident, $helper:ident = $dir:ident;)+) => {$(
        #[doc = concat!("`niji_math::trig::quick::plain::", stringify!($dir), "` or FMA build in a directed rounding mode.")]
        #[inline(always)]
        pub(crate) fn $name(x: f64, mode: niji_math::Rounding) -> Option<f64> {
            if matches!(mode, niji_math::Rounding::Up) { $helper::<true>(x) } else { $helper::<false>(x) }
        }

        #[inline(always)]
        fn $helper<const UP: bool>(x: f64) -> Option<f64> {
            if crate::dispatch::fma() {
                // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
                #[allow(unsafe_code)]
                return unsafe { niji_math::trig::quick::fused::$dir::<UP>(x) };
            }
            niji_math::trig::quick::plain::$dir::<UP>(x)
        }
    )+};
}

trig_directed! {
    sin_directed, sin_directed_in = sin_directed;
    cos_directed, cos_directed_in = cos_directed;
    tan_directed, tan_directed_in = tan_directed;
}

/// The `double` sin, cos, tan quick phase alone (D-10.51, D-10.61) in its
/// build chosen at startup (as [`exp_nearest`](super::exp_nearest)): `which` 0 sin, 1 cos,
/// otherwise tan; the correctly rounded result or `None` when the rounding test fails (tests).
// TIER(trig::sin): selftest dispatch for sin/cos/tan Tier-1 quick phase (D-10.51, D-10.61).
#[cfg(feature = "selftest")]
pub(crate) fn trig_quick(which: u8, x: f64) -> Option<f64> {
    use niji_math::trig::quick::{fused, plain};
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: each arm below calls one FMA build kernel, as in `exp_nearest`.
        #[allow(unsafe_code)]
        return match which {
            // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
            0 => unsafe { fused::sin_quick(x) },
            // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
            1 => unsafe { fused::cos_quick(x) },
            // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
            _ => unsafe { fused::tan_quick(x) },
        };
    }
    match which {
        0 => plain::sin_quick(x),
        1 => plain::cos_quick(x),
        _ => plain::tan_quick(x),
    }
}

/// The `double` `sincos` quick phase alone in its build chosen at startup (tests).
// TIER(trig::sincos): selftest entry dispatching sincos Tier-1 quick phase (SSE2/FMA).
#[cfg(feature = "selftest")]
pub(crate) fn sincos_quick(x: f64) -> Option<(f64, f64)> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::trig::quick::fused::sincos_quick(x) };
    }
    niji_math::trig::quick::plain::sincos_quick(x)
}

/// The `double` `sincos` fast path in its build chosen at startup (as
/// [`exp_nearest`](super::exp_nearest)): both results or `None`.
#[inline(always)]
pub(crate) fn sincos_nearest(x: f64) -> Option<(f64, f64)> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::trig::quick::fused::sincos_tiered(x) };
    }
    niji_math::trig::quick::plain::sincos_tiered(x)
}

/// The `double` `cexp` quick tier (D-10.53) in its build chosen at startup (as
/// [`exp_nearest`](super::exp_nearest); the two builds agree bit for bit): both parts or `None`.
#[inline(always)]
pub(crate) fn cexp_nearest(x: f64, y: f64) -> Option<(f64, f64)> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::complex_fast::fused::cexp_nearest(x, y) };
    }
    niji_math::complex_fast::cexp_nearest(x, y)
}

/// The `double` `cpow` quick tier in its build chosen at startup (as [`cexp_nearest`]): both
/// parts or `None`.
#[inline(always)]
pub(crate) fn cpow_nearest(x: f64, y: f64, c: f64, d: f64) -> Option<(f64, f64)> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::complex_fast::pow::fused::cpow_nearest(x, y, c, d) };
    }
    niji_math::complex_fast::pow::cpow_nearest(x, y, c, d)
}
