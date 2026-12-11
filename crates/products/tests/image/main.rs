//! The image area of the products tests (PRODUCTS-AREA-BINARIES, D-X.218): the tests of the built library's image
//! rather than of one interface: the page faults of short static programs and of the heap's first allocations, the
//! `.lbss` placement of large tables, the relocations of the built-in iconv tables, the symbol table tools read, and
//! the allocator's introspection and debugging interfaces, and the calls start-up and the common paths make under a
//! server's seccomp profile (`sandbox_products`, no section: every libc change selects it). Each module is one former
//! `*_products` target of niji, unchanged; its tests are `<module>::<name>` (`xtask/src/products_area.rs` maps them). The start-up layout tests
//! (`affected`'s `LAYOUT_TESTS`) and the second-pass products (`nextest::PASS2_PRODUCTS`) of this area are named by
//! module.
// Each module includes the support helpers it needs by path, as it did as a target of its own, so a module is
// unchanged by the move and `affected` maps a helper to the modules that include it; the copies are the price.
#![allow(clippy::duplicate_mod)]
mod cold_bss_products;
mod heap_meta_products;
mod hot_text_products;
mod iconv_reloc_products;
mod mallocdbg_products;
mod sandbox_products;
mod tool_symtab_products;
