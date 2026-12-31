//! Boundary wrappers for the `float` erf, erfc family (leaf FMA MXCSR-free one-pass dispatch).

fma_onepass32_entry! {
    erff_entry, erff_fma =>
        niji_math::fast32::erf_fused::erf_onepass_leaf,
        niji_math::fast32::erf_onepass_leaf,
        niji_math::fast32::erf;
    erfcf_entry, erfcf_fma =>
        niji_math::fast32::erf_fused::erfc_onepass_leaf,
        niji_math::fast32::erfc_onepass_leaf,
        niji_math::fast32::erfc;
}
