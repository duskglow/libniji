//! Boundary wrappers for the `float` tgamma, lgamma family (leaf FMA in-place dispatch).

fma_lgamma_entry! {
    lgammaf_entry, lgammaf_fma (x: f32) =>
        niji_math::fast32::gamma_fused::lgamma_nearest_leaf(x, crate::hot::fpregs::widen),
        niji_math::fast32::lgamma_nearest_leaf(x, crate::hot::fpregs::widen),
        niji_math::special::lgamma;
}
