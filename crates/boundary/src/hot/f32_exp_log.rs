//! Boundary wrappers for the `float` exp/log family (leaf FMA tail-call dispatch).

/// Leaf FMA-dispatched `powf` entry: zero stack spills and zero MXCSR reads on the hot path.
#[inline(always)]
pub(crate) fn powf_entry(x: f32, y: f32) -> f32 {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: dispatch::fma() holds only when CPU has FMA and OS saves AVX.
        #[allow(unsafe_code)]
        return unsafe { powf_fma(x, y) };
    }
    if let Some(v) = niji_math::fast32::pow_onepass_leaf(x, y) {
        return v;
    }
    powf_sse_miss(x, y)
}

#[target_feature(enable = "fma")]
fn powf_fma(x: f32, y: f32) -> f32 {
    if let Some(v) = niji_math::fast32::exp_log_fused::pow_onepass_leaf(x, y) {
        return v;
    }
    powf_fma_miss(x, y)
}

#[target_feature(enable = "fma")]
#[cold]
#[inline(never)]
fn powf_fma_miss(x: f32, y: f32) -> f32 {
    if let Some(v) = niji_math::fast32::exp_log_fused::pow_onepass_miss(x, y) {
        return v;
    }
    crate::mathret::elem2_32_onepass_cold(x, y, |(x, y), m| niji_math::real::Real::pow(x, y, m))
}

#[cold]
#[inline(never)]
fn powf_sse_miss(x: f32, y: f32) -> f32 {
    if let Some(v) = niji_math::fast32::pow_onepass_miss(x, y) {
        return v;
    }
    crate::mathret::elem2_32_onepass_cold(x, y, |(x, y), m| niji_math::real::Real::pow(x, y, m))
}

fma_onepass32_entry! {
    expf_entry, expf_fma =>
        niji_math::fast32::exp_log_fused::exp_onepass_leaf,
        niji_math::fast32::exp_onepass_leaf,
        niji_math::real::Real::exp;
    exp2f_entry, exp2f_fma =>
        niji_math::fast32::exp_log_fused::exp2_onepass_leaf,
        niji_math::fast32::exp2_onepass_leaf,
        niji_math::real::Real::exp2;
    exp10f_entry, exp10f_fma =>
        niji_math::fast32::exp_log_fused::exp10_onepass_leaf,
        niji_math::fast32::exp10_onepass_leaf,
        niji_math::real::Real::exp10;
    log1pf_entry, log1pf_fma =>
        niji_math::fast32::exp_log_fused::log1p_onepass_leaf,
        niji_math::fast32::log1p_onepass_leaf,
        niji_math::real::Real::log1p;
}
