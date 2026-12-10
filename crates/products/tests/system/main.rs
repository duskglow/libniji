//! The system area of the products tests (PRODUCTS-AREA-BINARIES, D-X.218): the tests that run the
//! products in private mount, user or PID namespaces over the real /etc, /proc, /var and /dev, or
//! start servers of their own: administration, catalogs, DNS and netdb, file trees and mount tables,
//! no /proc, the name-service cache, patterns, POSIX IPC, processes, syslog, terminals and users.
//! The whole binary is nextest's `privileged` group (one test at a time). Each module is one former
//! `*_products` target of niji, unchanged; its tests are `<module>::<name>`
//! (`xtask/src/products_area.rs` maps them).
// Each module includes the support helpers it needs by path, as it did as a target of its own, so a module is
// unchanged by the move and `affected` maps a helper to the modules that include it; the copies are the price.
#![allow(clippy::duplicate_mod)]
mod admin_products;
mod catalogs_products;
mod dns_products;
mod fstree_products;
mod mntent_products;
mod netdb_products;
mod noproc_products;
mod nscache_products;
mod patterns_products;
mod posixipc_products;
mod process_products;
mod syslog_products;
mod terminals_products;
mod users_products;
