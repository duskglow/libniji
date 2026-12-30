//! Boundary wrappers for the `float` exp/log family (add new wrappers here, not in
//! `hot/mod.rs`).

/// `powf`'s one-pass kernel in the build chosen at startup (SSE2 or FMA; D-10.25, D-10.78).
// TIER(niji_math::pow::pow): FMA-dispatched one-pass f32 powf entry; cbench_libm powf
#[inline(always)]
pub(crate) fn powf_onepass(x: f32, y: f32) -> Option<f32> {
    if crate::dispatch::fma() {
        // UNSAFE(hot-kernel) SAFETY: as in `exp_nearest`.
        #[allow(unsafe_code)]
        return unsafe { niji_math::fast32::exp_log_fused::pow_onepass_any(x, y) };
    }
    niji_math::fast32::pow_onepass_any(x, y)
}
