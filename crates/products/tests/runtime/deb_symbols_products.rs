//! The system packages' symbols step on the gate's products (SL-SYMBOLS-NODES). No spec clause:
//! release packaging (plan/system-libc.md section 3.2; deb-symbols(5) is the specification).
//!
//! `tools/deb/build.sh --flavour system --symbols-only` stages libc6's libraries from
//! `target/niji` and runs `tools/deb/symbols.py`, which stops on a version node without a
//! dependency rule and on exports the specification does not list. Run here, a change that adds a
//! node (the version script in `xtask/src/so.rs`, `spec/abi`, csys) or edits `tools/deb/` goes red
//! on its own branch, not on the next system build. The version nodes and exports do not depend on
//! the flavour's prefix, so the gate's products stand in for the system build's. Then each symbol
//! of a libniji-only node `NIJI_<KIND>_<n>` must name the template `| niji-<kind>-abi (>= <n>)`,
//! and libc6's `Provides:` must offer that package at that level or newer, and libc6 must ship
//! libresolv.so.2 with `ns_initparse` and `ns_parserr` at GLIBC_2.9 (issue #5). Needs the products
//! (`cargo xtask so`), `sh`, `python3`, `readelf` and `strip`; without the tools it says so and passes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, missing_docs)]
#[path = "../../../core/tests/support/skip_note.rs"]
mod skip_note;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The files of the symbols step, named here as paths so that `cargo xtask affected` selects this
/// test for a change to any of them (the driver, the system flavour, the generator, and the
/// packages' contents and control fields as data: PKG-MANIFEST).
const STEP: [&str; 6] = [
    "tools/deb/build.sh",
    "tools/deb/system.sh",
    "tools/deb/symbols.py",
    "tools/deb/manifest.py",
    "tools/deb/manifest.tsv",
    "tools/deb/control.tsv",
];

#[test]
fn every_version_node_has_a_dependency_rule() {
    // no spec clause (packaging; plan/system-libc.md section 3.2, SL-SYMBOLS-NODES).
    if let Some(t) = ["sh", "python3", "readelf", "strip"].into_iter().find(|t| skip_note::missing(t)) {
        skip_note::skipped(&format!("skipped: no {t}"));
        return;
    }
    let products = root().join("target/niji");
    assert!(products.join("libc.so.6").exists(), "the products are missing: run `cargo xtask so`");
    let work = root().join("target/deb-symbols-products").join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&work);
    for f in STEP {
        assert!(root().join(f).is_file(), "{f} is missing");
    }
    let o = Command::new("sh")
        .arg(root().join(STEP[0]))
        .args(["--flavour", "system", "--symbols-only", "--version", "2.39+niji19700101.1-1"])
        .arg("--products")
        .arg(&products)
        .arg("--work")
        .arg(&work)
        .arg("--out")
        .arg(work.join("out"))
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "the symbols step failed: {err}");
    let debian = work.join("stage/libc6/DEBIAN");
    let symbols = std::fs::read_to_string(debian.join("symbols")).unwrap();
    let control = std::fs::read_to_string(debian.join("control")).unwrap();

    // Templates per library block, then each libniji-only node's symbols against them.
    let mut templates: Vec<String> = Vec::new();
    let mut named: BTreeMap<String, u32> = BTreeMap::new();
    let mut lines = 0;
    for line in symbols.lines() {
        if !line.starts_with([' ', '|', '*']) {
            templates.clear();
        } else if let Some(t) = line.strip_prefix("| ") {
            templates.push(t.to_string());
        } else if let Some(rest) = line.strip_prefix(' ') {
            let f: Vec<&str> = rest.split_whitespace().collect();
            let Some((_, node)) = f[0].split_once('@') else { continue };
            let Some(kl) = node.strip_prefix("NIJI_").filter(|k| *k != "PRIVATE") else { continue };
            let (kind, level) = kl.rsplit_once('_').unwrap_or_else(|| panic!("{line}: not NIJI_<KIND>_<n>"));
            let pkg = format!("niji-{}-abi", kind.to_lowercase());
            let want = format!("{pkg} (>= {level})");
            let id: usize = f.get(2).and_then(|i| i.parse().ok()).unwrap_or_else(|| panic!("{line}: no template"));
            assert_eq!(templates.get(id - 1), Some(&want), "{line}: template {id} of {templates:?}");
            let level: u32 = level.parse().unwrap();
            let top = named.entry(pkg).or_insert(level);
            *top = (*top).max(level);
            lines += 1;
        }
    }
    assert!(lines > 0 && named.contains_key("niji-native-abi"), "no libniji-only node in the symbols file: {named:?}");
    let provides = control.lines().find_map(|l| l.strip_prefix("Provides: ")).unwrap_or_default();
    for (pkg, level) in &named {
        let offered = provides.split(", ").find_map(|p| p.strip_prefix(&format!("{pkg} (= "))?.strip_suffix(')')?.parse::<u32>().ok());
        assert!(offered.is_some_and(|o| o >= *level), "libc6 Provides '{provides}': no {pkg} (= {level} or newer)");
    }
    // libc6 ships libresolv.so.2 (issue #5): its block lists the GLIBC_2.9 parsers that Debian's
    // libkrb5.so.3 binds.
    let resolv: Vec<&str> = symbols.lines().skip_while(|l| !l.starts_with("libresolv.so.2 ")).skip(1).take_while(|l| l.starts_with([' ', '|', '*'])).collect();
    for s in ["ns_initparse@GLIBC_2.9 ", "ns_parserr@GLIBC_2.9 "] {
        assert!(resolv.iter().any(|l| l.trim_start().starts_with(s)), "libc6's symbols file has no {s}in a libresolv.so.2 block");
    }
    let _ = std::fs::remove_dir_all(&work);
}

/// The mode step of `cargo xtask so`, named as a path so that `cargo xtask affected` selects the test below.
const MODE_STEP: &str = "xtask/src/product_modes.rs";

/// no spec clause (D-X.254: libniji ignores a library, locale or zone file its group or others can
/// write). Whatever the umask of the role that built them (the gate runs under 0002 on some), no
/// product in `target/niji` is group- or other-writable: a set-ID program, and the packages that
/// stage these files, see the modes of an installed tree.
#[test]
fn no_product_is_group_or_other_writable() {
    use std::os::unix::fs::PermissionsExt as _;
    assert!(root().join(MODE_STEP).is_file(), "{MODE_STEP} moved: name it again here");
    let products = root().join("target/niji");
    if !products.join("libc.so.6").is_file() {
        skip_note::skipped("skipped: no products (cargo xtask so)");
        return;
    }
    let mut bad = Vec::new();
    let mut todo = vec![products.clone()];
    while let Some(p) = todo.pop() {
        let m = std::fs::symlink_metadata(&p).unwrap();
        if m.is_dir() {
            todo.extend(std::fs::read_dir(&p).unwrap().map(|e| e.unwrap().path()));
        }
        if !m.file_type().is_symlink() && m.permissions().mode() & 0o022 != 0 {
            bad.push(format!("{} {:o}", p.strip_prefix(&products).unwrap().display(), m.permissions().mode() & 0o7777));
        }
    }
    bad.sort();
    assert!(bad.is_empty(), "{} product(s) group- or other-writable, first: {:?}", bad.len(), &bad[..bad.len().min(5)]);
}
