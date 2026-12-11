//! The math area of the products tests (PRODUCTS-AREA-BINARIES, D-X.218): libm against the reference
//! and the multi-precision oracle, the elementary, special, exact and complex functions in every
//! format, and the x87 NaN encodings. Each module is one former `*_products` target of niji-math,
//! unchanged; its tests are `<module>::<name>` (`xtask/src/products_area.rs` maps them). Verdict and
//! value cache keys and shard counts use the module name (`skip_note::SET`), the old target name.
// Each module includes the support helpers it needs by path, as it did as a target of its own, so a module is
// unchanged by the move and `affected` maps a helper to the modules that include it; the copies are the price.
#![allow(clippy::duplicate_mod)]
mod complex_f128_products;
mod complex_ld_cr_products;
mod complex_ld_products;
mod complex_products;
mod elem_f128_products;
mod elem_ld_products;
mod elem_products;
mod exact_products;
mod special_f128_products;
mod special_ld_products;
mod special_products;
// ARCH(x86_64): the x87 80-bit NaN and invalid encodings are x86-64 long double's (the module tags its own seams).
mod x87_nan_products;
