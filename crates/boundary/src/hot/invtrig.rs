//! The `double` inverse-trigonometric and `hypot` family's boundary wrappers.

use super::sqrtsd;

/// The `double` inverse-trigonometric and `hypot` fast paths in
/// their build chosen at startup (as [`exp_nearest`](super::exp_nearest); the two builds agree bit for bit).
macro_rules! invtrig_nearest {
    ($($name:ident($($a:ident),+) [$($s:expr)?];)+) => {$(
        #[doc = concat!("`niji_math::invtrig::", stringify!($name), "` in the build chosen at startup.")]
        #[inline(always)]
        pub(crate) fn $name($($a: f64),+) -> Option<f64> {
            if crate::dispatch::fma() {
                // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
                #[allow(unsafe_code)]
                return unsafe { niji_math::invtrig::fused::$name($($a),+ $(, $s)?) };
            }
            niji_math::invtrig::$name($($a),+ $(, $s)?)
        }
    )+};
}

invtrig_nearest! {
    atan_nearest(x) [];
    asin_nearest(x) [sqrtsd];
    acos_nearest(x) [sqrtsd];
    atan2_nearest(y, x) [];
    hypot_nearest(x, y) [sqrtsd];
}

/// `niji_math::invtrig::hypot_rounded` (the `double` `hypot` kernel in every direction, D-10.104)
/// on the hardware root ([`super::Hw`]), in the build chosen at startup (
/// the two builds agree bit for bit). Runs in the default MXCSR, as the kernel requires.
#[inline(always)]
pub(crate) fn hypot_rounded(x: f64, y: f64, mode: niji_math::status::Rounding) -> Option<(f64, niji_math::status::Status)> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::invtrig::fused::hypot_rounded::<super::Hw>(x, y, mode) };
    }
    niji_math::invtrig::hypot_rounded::<super::Hw>(x, y, mode)
}

/// The `double` `csqrt` quick tier (D-10.74) with the hardware root in the build chosen at
/// startup: both parts or `None`.
#[inline(always)]
pub(crate) fn csqrt_nearest(x: f64, y: f64) -> Option<(f64, f64)> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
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
