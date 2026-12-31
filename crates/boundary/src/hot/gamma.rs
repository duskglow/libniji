//! Boundary wrappers for the `double` tgamma, lgamma family (leaf FMA in-place dispatch).

fma_lgamma_entry! {
    lgamma_entry, lgamma_fma (x: f64) =>
        niji_math::fast_gamma::fused::lgamma_leaf(x),
        niji_math::fast_gamma::lgamma_leaf(x),
        niji_math::special::lgamma;
}
