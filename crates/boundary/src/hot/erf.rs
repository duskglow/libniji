//! The `double` erf, erfc family's boundary wrappers (leaf FMA tail-call dispatch).

use niji_math::{fast_special as fs, special as sp};

fma_elem_entry! { tier1_1;
    erf_entry, erf_fma (x: f64) -> f64 => fs::fused::erf_nearest(x), fs::erf_nearest(x), sp::erf;
    erfc_entry, erfc_fma (x: f64) -> f64 => fs::fused::erfc_nearest(x), fs::erfc_nearest(x), sp::erfc;
}
