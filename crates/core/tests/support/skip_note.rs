//! Run-time skips and measured counts that show (MSGFMT-SILENT-PASS, COST-TEST-COUNTS: [`measured`]). A test whose tool is missing (`cc`, `msgfmt`,
//! `gencat`, ...) returns early and passes; libtest hides an `eprintln!` of a passing test, so
//! that pass said nothing. [`skipped`] writes the line straight to the process's stderr, which
//! libtest does not capture (`cargo test` shows it in the log), and appends it to the file named
//! by `NIJI_SKIP_LOG` when that is set (`cargo xtask nextest` sets it, because nextest hides the
//! output of a passing test, and prints the collected lines after its report).
//!
//! The line is `SKIPPED <test binary>: <what is missing>` (TEST-SILENT-SKIPS; `cargo xtask affected` counts them): the convention of the namespace tests.
//! [`missing`] answers "is this tool absent", and `NIJI_FORCE_NO_TOOLS=msgfmt,gencat` makes it
//! answer yes for the named tools (no root, no uninstalling), to see the skip path on any host.
//! A tool that exists is never reported missing unless it is named there.
#![allow(dead_code)]

use std::io::Write;
use std::process::{Command, Stdio};

/// Whether `tool` cannot be run: named in `NIJI_FORCE_NO_TOOLS` (a comma list), or `tool --version`
/// does not start.
pub(crate) fn missing(tool: &str) -> bool {
    forced(tool, std::env::var("NIJI_FORCE_NO_TOOLS").ok().as_deref())
        || Command::new(tool).arg("--version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_err()
}

/// Whether `list` (the value of `NIJI_FORCE_NO_TOOLS`) names `tool`.
fn forced(tool: &str, list: Option<&str>) -> bool {
    list.is_some_and(|l| l.split(',').any(|t| t.trim() == tool))
}

/// Report a run-time skip: `msg` is what was missing, with or without a leading `skipped: `.
pub(crate) fn skipped(msg: &str) {
    note("SKIPPED", msg.strip_prefix("skipped: ").unwrap_or(msg));
}

/// Record a measured number a cost or count test checks against its bound (COST-TEST-COUNTS): the
/// line `COUNT <test binary>: <msg>` goes where [`skipped`]'s does, so a passing run records the
/// number (`cargo xtask nextest` prints the collected lines after its report) and a green run
/// compares with a red one. `msg` names the quantity, the measured value and the bound.
pub(crate) fn measured(msg: &str) {
    note("COUNT", msg);
}

/// The test set a line names, from the module path of this file's copy: the module ending in `_products` (one
/// former products target, now a module of an area binary of niji-products, PRODUCTS-AREA-BINARIES), else the
/// crate, which is the test binary. A `const fn`, so [`SET`] can key caches and size shards at compile time.
const fn test_set(path: &'static str) -> &'static str {
    const SUFFIX: &[u8] = b"_products";
    let b = path.as_bytes();
    let (mut start, mut i, mut first) = (0, 0, None);
    while i <= b.len() {
        if i == b.len() || b[i] == b':' {
            let (_, rest) = b.split_at(start);
            let (part, _) = rest.split_at(i - start);
            if first.is_none() {
                first = Some(part);
            }
            if part.len() >= SUFFIX.len() && same(part.split_at(part.len() - SUFFIX.len()).1, SUFFIX) {
                return as_str(part);
            }
            start = i + 2;
            i += 2;
        } else {
            i += 1;
        }
    }
    match first {
        Some(part) => as_str(part),
        None => path,
    }
}

/// The test set of the including test (`test_set` of this copy's module path): the products module, else the test
/// binary. It is the logical name a former products target had as `CARGO_CRATE_NAME`, so verdict and value cache
/// keys and shard counts keyed on it stay the same when the target becomes a module of an area binary.
pub(crate) const SET: &str = test_set(module_path!());

/// `b` as text (a slice of a module path, so always UTF-8).
const fn as_str(b: &'static [u8]) -> &'static str {
    match std::str::from_utf8(b) {
        Ok(s) => s,
        Err(_) => "",
    }
}

/// Byte equality usable in a const context.
const fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

// The module ending in `_products` wins over the area binary; with none, the crate (the test binary) is the set.
const _: () = assert!(same(test_set("math::special_ld_products::skip_note").as_bytes(), b"special_ld_products"));
const _: () = assert!(same(test_set("complex_products::skip_note").as_bytes(), b"complex_products"));
const _: () = assert!(same(test_set("core_contracts::skip_note").as_bytes(), b"core_contracts"));
const _: () = assert!(same(test_set("nscache").as_bytes(), b"nscache"));

/// `<kind> <test binary>: <body>` to stderr and appended to `NIJI_SKIP_LOG` when that is set.
fn note(kind: &str, body: &str) {
    let exe = SET;
    let line = format!("{kind} {exe}: {body}\n");
    let _ = std::io::stderr().write_all(line.as_bytes());
    if let Some(path) = std::env::var_os("NIJI_SKIP_LOG") {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = f.write_all(line.as_bytes());
        }
    }
}
