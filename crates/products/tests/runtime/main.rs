//! The runtime area of the products tests (D-X.218): the products' run-time services end to
//! end against the reference: asynchronous I/O, timers, backtraces, C++ exceptions and forced unwinding, the start
//! files and profiling, `libthread_db`, `libmvec`, the name lookups and DNS parsers of libresolv, host.conf, address
//! conversion, the iconv code space, default symbol versions, and the shipped sonames, symbols and test-only hooks.
//! Each module is one former `*_products` target of niji (failinject: of niji-boundary), unchanged; its tests are
//! `<module>::<name>` (`xtask/src/products_area.rs` maps them). `aio_products` runs beside nextest's `privileged`
//! group at its priority; `timers_products` is a second-pass products module (`nextest::PASS2_PRODUCTS`).
// Each module includes the support helpers it needs by path, as it did as a target of its own, so a module is
// unchanged by the move and `affected` maps a helper to the modules that include it; the copies are the price.
#![allow(clippy::duplicate_mod)]
mod aio_products;
mod backtrace_products;
mod bincompat_corpus_products;
mod crt_products;
mod cxx_throw_products;
mod deb_symbols_products;
mod digits_dots_products;
mod failinject_products;
mod forced_unwind_products;
mod gai_down_products;
mod gai_queue_products;
mod gmon_products;
mod hostconf_diag_products;
mod hostconf_env_products;
mod iconv_codespace_products;
mod legacy_default_products;
mod libmvec_products;
mod netaddr_products;
mod ns_parse_products;
mod sonames_products;
mod thread_db_products;
mod timers_products;
