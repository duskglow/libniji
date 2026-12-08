//! DEB-LOADER-PREFIX: the system packages' check that their dynamic loader was built with prefix `/`
//! (`tools/deb/loader-prefix.sh`, called by `tools/deb/check-system.sh` section 2).
//!
//! * The loader `cargo xtask so` builds (prefix `/`, under target/niji) passes: it holds COMPAT-19's fixed vendor
//!   directory `/usr/lib/niji/execstack.d` (D-27.102), the one `/usr/lib/niji` path every flavour names.
//! * A sysroot (coexist) loader fails, in each form its prefix takes in the binary: one string `/usr/lib/niji/...`,
//!   or the overlapping 8-byte immediates `/usr/lib` and `lib/niji` that leave no `/usr/lib/niji` string at all
//!   (the form found in the coexist loader of snapshot 2026-12-08.1); also when the vendor directory is present too.
//! * check-system.sh fails a system package set whose loader the script rejects, with the script's reason.
//!
//! Trace: no spec clause (release packaging).

#![allow(clippy::disallowed_methods)] // a host tool's test: S8 governs the library crates only

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("tree root").to_path_buf()
}

/// Runs the script on `file`: (exit status, stdout).
fn check(file: &Path) -> (i32, String) {
    let out = Command::new("sh").arg(root().join("tools/deb/loader-prefix.sh")).arg(file).output().expect("run sh");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A scratch file holding `bytes` between ELF-like filler, judged by the script.
fn check_bytes(name: &str, bytes: &[u8]) -> (i32, String) {
    let dir = std::env::temp_dir().join(format!("deb-loader-prefix-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("scratch dir");
    let path = dir.join(name);
    let mut body = b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0".to_vec();
    body.extend_from_slice(bytes);
    body.extend_from_slice(b"\0/usr/lib/x86_64-linux-gnu\0/etc/ld.so.cache\0");
    fs::write(&path, &body).expect("write scratch loader");
    let r = check(&path);
    let _ = fs::remove_file(&path);
    r
}

const VENDOR: &[u8] = b"/usr/lib/niji/execstack.d";

#[test]
fn deb_loader_prefix_built_loader_passes() {
    let ld = root().join("target/niji/ld-linux-x86-64.so.2");
    assert!(ld.is_file(), "{} is missing: run `cargo xtask so` first", ld.display());
    let (rc, out) = check(&ld);
    assert_eq!(rc, 0, "the prefix-/ loader {} was rejected: {out}", ld.display());
}

#[test]
fn deb_loader_prefix_vendor_directory_alone_passes() {
    assert_eq!(check_bytes("none", b"\0").0, 0, "a loader naming no lib/niji path was rejected");
    let mut b = VENDOR.to_vec();
    b.extend_from_slice(b"\0refused: see ");
    b.extend_from_slice(VENDOR);
    b.push(0);
    let (rc, out) = check_bytes("vendor", &b);
    assert_eq!(rc, 0, "a loader naming only {} was rejected: {out}", String::from_utf8_lossy(VENDOR));
}

#[test]
fn deb_loader_prefix_sysroot_forms_fail() {
    let cases: [(&str, Vec<u8>); 4] = [
        // the 13-byte prefix as two overlapping 8-byte immediates, as a compiler emits it (no /usr/lib/niji string)
        ("immediates", b"\xb8/usr/lib\x00\xb8lib/niji\x00".to_vec()),
        ("string", b"/usr/lib/niji/lib\0".to_vec()),
        ("cache", b"/usr/lib/niji/etc/ld.so.cache\0".to_vec()),
        ("with-vendor", [VENDOR, b"\0/usr/lib/niji/usr/lib/x86_64-linux-gnu\0"].concat()),
    ];
    for (name, bytes) in cases {
        let (rc, out) = check_bytes(name, &bytes);
        assert_eq!(rc, 1, "{name}: a sysroot loader passed (stdout: {out:?})");
        assert!(out.contains("sysroot prefix /usr/lib/niji"), "{name}: no reason printed: {out:?}");
    }
}

#[test]
fn deb_loader_prefix_missing_file_is_an_error() {
    let (rc, out) = check(Path::new("/nonexistent/deb-loader-prefix/ld.so"));
    assert_eq!(rc, 2, "a missing loader gave {rc}: {out}");
}

#[test]
fn deb_loader_prefix_check_system_fails_on_its_reason() {
    let text = fs::read_to_string(root().join("tools/deb/check-system.sh")).expect("read check-system.sh");
    let call = text.lines().any(|l| {
        let l = l.trim();
        l.starts_with("why=$(sh \"$here/loader-prefix.sh\" \"$lib/ld-linux-x86-64.so.2\")") && l.ends_with("|| fail \"$why\"")
    });
    assert!(call, "check-system.sh does not fail the package set on loader-prefix.sh's verdict for its loader");
}
