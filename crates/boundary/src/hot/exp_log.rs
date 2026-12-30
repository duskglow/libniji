//! The `double` exp/log family's boundary wrappers (leaf FMA tail-call dispatch).

use niji_math::fast64::{self as f64m, quick as qe, quick_log as ql, quick_pow as qp};
use niji_math::real::Real;

fma_elem_entry! { dir_1;
    exp_entry, exp_fma, exp_fma_miss, exp_fma_dir, exp_sse_miss (x: f64) -> f64 =>
        qe::fused::exp_leaf(x), f64m::fused::exp_nearest(x), qe::fused::exp_directed,
        qe::exp_leaf(x), f64m::exp_nearest(x), qe::exp_directed, Real::exp;
}

fma_elem_entry! { dir_1_fma;
    log_entry, log_fma, log_fma_miss, log_fma_dir, log_sse_miss (x: f64) -> f64 =>
        ql::fused::log_leaf(x), f64m::fused::log_nearest(x), ql::fused::log_directed(x),
        ql::log_leaf(x), f64m::log_nearest(x), Real::log;
}

fma_elem_entry! { dir_2;
    pow_entry, pow_fma, pow_fma_miss, pow_fma_dir, pow_sse_miss (x: f64, y: f64) -> f64 =>
        qp::fused::pow_leaf(x, y), f64m::fused::pow_nearest(x, y), qp::fused::pow_directed,
        qp::pow_leaf(x, y), f64m::pow_nearest(x, y), qp::pow_directed, |(x, y), m| Real::pow(x, y, m);
}

fma_elem_entry! { tier2_1;
    exp2_entry, exp2_fma, exp2_fma_miss, exp2_sse_miss (x: f64) -> f64 =>
        qe::fused::exp2_leaf(x), f64m::fused::exp2_nearest(x), qe::exp2_leaf(x), f64m::exp2_nearest(x), Real::exp2;
    exp10_entry, exp10_fma, exp10_fma_miss, exp10_sse_miss (x: f64) -> f64 =>
        qe::fused::exp10_leaf(x), f64m::fused::exp10_nearest(x), qe::exp10_leaf(x), f64m::exp10_nearest(x), Real::exp10;
    expm1_entry, expm1_fma, expm1_fma_miss, expm1_sse_miss (x: f64) -> f64 =>
        qe::fused::expm1_leaf(x), f64m::fused::expm1_nearest(x), qe::expm1_leaf(x), f64m::expm1_nearest(x), Real::expm1;
    log2_entry, log2_fma, log2_fma_miss, log2_sse_miss (x: f64) -> f64 =>
        ql::fused::log2_leaf(x), f64m::fused::log2_nearest(x), ql::log2_leaf(x), f64m::log2_nearest(x), Real::log2;
    log10_entry, log10_fma, log10_fma_miss, log10_sse_miss (x: f64) -> f64 =>
        ql::fused::log10_leaf(x), f64m::fused::log10_nearest(x), ql::log10_leaf(x), f64m::log10_nearest(x), Real::log10;
    log1p_entry, log1p_fma, log1p_fma_miss, log1p_sse_miss (x: f64) -> f64 =>
        ql::fused::log1p_leaf(x), f64m::fused::log1p_nearest(x), ql::log1p_leaf(x), f64m::log1p_nearest(x), Real::log1p;
}

fma_elem_entry! { tier1_1;
    cbrt_entry, cbrt_fma (x: f64) -> f64 => f64m::fused::cbrt_nearest(x), f64m::cbrt_nearest(x), Real::cbrt;
}

#[cfg(feature = "selftest")]
macro_rules! selftest_fma_bridge {
    ($($name:ident ($($p:ident : $pt:ty),+) -> $ret:ty => $fma_call:expr, $sse_call:expr;)+) => {$(
        pub(crate) fn $name($($p: $pt),+) -> $ret {
            if crate::dispatch::fma() {
                // UNSAFE(hot-kernel) SAFETY: dispatch::fma() holds only when CPU has FMA and OS saves AVX.
                #[allow(unsafe_code)]
                return unsafe { $fma_call };
            }
            $sse_call
        }
    )+};
}

#[cfg(feature = "selftest")]
selftest_fma_bridge! {
    exp_nearest(x: f64) -> Option<f64> => qe::fused::exp_tiered(x), qe::exp_tiered(x);
    exp_quick(x: f64) -> Option<f64> => qe::fused::exp_quick(x), qe::exp_quick(x);
    exp_quick_parts(x: f64) -> Option<(f64, f64, f64)> => qe::fused::exp_quick_parts(x), qe::exp_quick_parts(x);
    exp2_quick(x: f64) -> Option<f64> => qe::fused::exp2_quick(x), qe::exp2_quick(x);
    exp2_quick_parts(x: f64) -> Option<(f64, f64, f64)> => qe::fused::exp2_quick_parts(x), qe::exp2_quick_parts(x);
    exp10_quick(x: f64) -> Option<f64> => qe::fused::exp10_quick(x), qe::exp10_quick(x);
    exp10_quick_parts(x: f64) -> Option<(f64, f64, f64)> => qe::fused::exp10_quick_parts(x), qe::exp10_quick_parts(x);
    expm1_quick(x: f64) -> Option<f64> => qe::fused::expm1_quick(x), qe::expm1_quick(x);
    expm1_quick_parts(x: f64) -> Option<(f64, f64)> => qe::fused::expm1_quick_parts(x), qe::expm1_quick_parts(x);
    log_nearest(x: f64) -> Option<f64> => ql::fused::log_tiered(x), ql::log_tiered(x);
    log_quick(x: f64) -> Option<f64> => ql::fused::log_quick(x), ql::log_quick(x);
    log_quick_parts(x: f64) -> Option<(f64, f64)> => ql::fused::log_quick_parts(x), ql::log_quick_parts(x);
    log2_nearest(x: f64) -> Option<f64> => ql::fused::log2_tiered(x), ql::log2_tiered(x);
    log10_nearest(x: f64) -> Option<f64> => ql::fused::log10_tiered(x), ql::log10_tiered(x);
    log1p_nearest(x: f64) -> Option<f64> => ql::fused::log1p_tiered(x), ql::log1p_tiered(x);
    pow_quick(x: f64, y: f64) -> Option<f64> => qp::fused::pow_quick(x, y), qp::pow_quick(x, y);
}

#[cfg(feature = "selftest")]
fn exp_directed_in<const UP: bool>(x: f64) -> Option<f64> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: dispatch::fma() verified.
        #[allow(unsafe_code)]
        return unsafe { qe::fused::exp_directed::<UP>(x) };
    }
    qe::exp_directed::<UP>(x)
}

#[cfg(feature = "selftest")]
pub(crate) fn exp_directed(x: f64, mode: niji_math::Rounding) -> Option<f64> {
    if matches!(mode, niji_math::Rounding::Up) { exp_directed_in::<true>(x) } else { exp_directed_in::<false>(x) }
}

#[cfg(feature = "selftest")]
pub(crate) fn log_directed(x: f64, _mode: niji_math::Rounding) -> Option<f64> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: dispatch::fma() verified.
        #[allow(unsafe_code)]
        return unsafe { ql::fused::log_directed(x) };
    }
    None
}

#[cfg(feature = "selftest")]
fn pow_directed_in<const UP: bool>(x: f64, y: f64) -> Option<f64> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: dispatch::fma() verified.
        #[allow(unsafe_code)]
        return unsafe { qp::fused::pow_directed::<UP>(x, y) };
    }
    qp::pow_directed::<UP>(x, y)
}

#[cfg(feature = "selftest")]
pub(crate) fn pow_directed((x, y): (f64, f64), mode: niji_math::Rounding) -> Option<f64> {
    if matches!(mode, niji_math::Rounding::Up) {
        pow_directed_in::<true>(x, y)
    } else {
        pow_directed_in::<false>(x, y)
    }
}

/// Selftest helper: quick phase of `log2`, `log10` or `log1p`.
// TIER(fast64::log_nearest): selftest dispatch for log2/log10/log1p quick parts and results.
#[cfg(feature = "selftest")]
pub(crate) fn log_family_quick(f: &str, x: f64) -> (Option<(f64, f64)>, Option<f64>) {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: dispatch::fma() verified.
        #[allow(unsafe_code)]
        return match f {
            "log2" => (
                // UNSAFE(hot-kernel) SAFETY: dispatch::fma() verified.
                unsafe { ql::fused::log2_quick_parts(x) },
                // UNSAFE(hot-kernel) SAFETY: dispatch::fma() verified.
                unsafe { ql::fused::log2_quick(x) },
            ),
            "log10" => (
                // UNSAFE(hot-kernel) SAFETY: dispatch::fma() verified.
                unsafe { ql::fused::log10_quick_parts(x) },
                // UNSAFE(hot-kernel) SAFETY: dispatch::fma() verified.
                unsafe { ql::fused::log10_quick(x) },
            ),
            _ => (
                // UNSAFE(hot-kernel) SAFETY: dispatch::fma() verified.
                unsafe { ql::fused::log1p_quick_parts(x) },
                // UNSAFE(hot-kernel) SAFETY: dispatch::fma() verified.
                unsafe { ql::fused::log1p_quick(x) },
            ),
        };
    }
    match f {
        "log2" => (ql::log2_quick_parts(x), ql::log2_quick(x)),
        "log10" => (ql::log10_quick_parts(x), ql::log10_quick(x)),
        _ => (ql::log1p_quick_parts(x), ql::log1p_quick(x)),
    }
}
