//! The text area of the products tests (PRODUCTS-AREA-BINARIES, D-X.218): command-line parsing,
//! formatted and wide I/O, diagnostics, the environment, locales, language packs, time formatting
//! and zones, iconv. Each module is one former `*_products` target, unchanged; its tests are
//! `<module>::<name>` (`xtask/src/products_area.rs` maps them).
// Each module includes the support helpers it needs by path, as it did as a target of its own, so a module is
// unchanged by the move and `affected` maps a helper to the modules that include it; the copies are the price.
#![allow(clippy::duplicate_mod)]
mod argp_products;
mod diag_products;
mod env_contract_products;
mod getopt_products;
mod iconv_charmaps_products;
mod iconv_listing_products;
mod iconv_products;
mod langpack_products;
mod locale_products;
mod monetary_products;
mod printf_corpus_products;
mod printf_products;
mod regex_corpus_products;
mod registry_products;
mod scanf_products;
mod stdio_products;
mod timefmt_products;
mod versions_products;
mod wstream_products;
mod zones_products;
