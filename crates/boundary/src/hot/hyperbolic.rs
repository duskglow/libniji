//! The hyperbolic family's boundary wrappers.

use super::{sqrtsd, sqrtsd_sse};
use niji_math::fast64::{self as f64m, quick as qe, quick_invhyp as qi};
use niji_math::real::Real;

/// The `float` asinh fast path with inline [`sqrtsd`].
#[inline(always)]
pub(crate) fn asinhf_nearest(x: f32) -> Option<f32> {
    niji_math::fast32::asinh_nearest_sqrt(x, sqrtsd_sse)
}

/// [`asinhf_nearest`] for acosh.
#[inline(always)]
pub(crate) fn acoshf_nearest(x: f32) -> Option<f32> {
    niji_math::fast32::acosh_nearest_sqrt(x, sqrtsd_sse)
}

fma_elem_entry! { tier2_1;
    sinh_entry, sinh_fma, sinh_fma_miss, sinh_sse_miss (x: f64) -> f64 =>
        qe::fused::sinh_leaf(x), f64m::fused::sinh_nearest(x), qe::sinh_leaf(x), f64m::sinh_nearest(x), Real::sinh;
    cosh_entry, cosh_fma, cosh_fma_miss, cosh_sse_miss (x: f64) -> f64 =>
        qe::fused::cosh_leaf(x), f64m::fused::cosh_nearest(x), qe::cosh_leaf(x), f64m::cosh_nearest(x), Real::cosh;
    tanh_entry, tanh_fma, tanh_fma_miss, tanh_sse_miss (x: f64) -> f64 =>
        qe::fused::tanh_leaf(x), f64m::fused::tanh_nearest(x), qe::tanh_leaf(x), f64m::tanh_nearest(x), Real::tanh;
}

fma_elem_entry! { tier1_1;
    asinh_entry, asinh_fma (x: f64) -> f64 =>
        qi::fused::asinh_quick(x, sqrtsd), qi::asinh_quick(x, sqrtsd_sse), Real::asinh;
    acosh_entry, acosh_fma (x: f64) -> f64 =>
        qi::fused::acosh_quick(x, sqrtsd), qi::acosh_quick(x, sqrtsd_sse), Real::acosh;
    atanh_entry, atanh_fma (x: f64) -> f64 => qi::fused::atanh_quick(x), qi::atanh_quick(x), Real::atanh;
}

/// Selftest helper: `asinh` quick phase in the build chosen at startup (D-10.65).
#[cfg(feature = "selftest")]
pub(crate) fn asinh_nearest(x: f64) -> Option<f64> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: dispatch::fma() holds only when CPU has FMA and OS saves AVX.
        #[allow(unsafe_code)]
        return unsafe { qi::fused::asinh_quick(x, sqrtsd) };
    }
    qi::asinh_quick(x, sqrtsd)
}

/// Selftest helper: [`asinh_nearest`] for `acosh`.
#[cfg(feature = "selftest")]
pub(crate) fn acosh_nearest(x: f64) -> Option<f64> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `asinh_nearest`.
        #[allow(unsafe_code)]
        return unsafe { qi::fused::acosh_quick(x, sqrtsd) };
    }
    qi::acosh_quick(x, sqrtsd)
}

/// Selftest helper: [`asinh_nearest`] for `atanh`.
#[cfg(feature = "selftest")]
pub(crate) fn atanh_nearest(x: f64) -> Option<f64> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `asinh_nearest`.
        #[allow(unsafe_code)]
        return unsafe { qi::fused::atanh_quick(x) };
    }
    qi::atanh_quick(x)
}

/// Selftest helper: `sinh` (`f = 0`), `cosh` (1) or `tanh` (2) quick phase alone (D-10.70).
// TIER(fast64::sinh_nearest): selftest dispatch for sinh/cosh/tanh Tier-1 quick phase (D-10.70).
#[cfg(feature = "selftest")]
pub(crate) fn hyp_quick(f: u8, x: f64) -> Option<f64> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `asinh_nearest`.
        #[allow(unsafe_code)]
        return unsafe { qe::fused::hyp_quick(f, x) };
    }
    qe::hyp_quick(f, x)
}
