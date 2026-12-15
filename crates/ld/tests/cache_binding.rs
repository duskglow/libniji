//! The cache's binding guard (LOADER-CACHE-SONAME, D-X.253, TRUSTED-FILES-DESIGN section 4): a
//! library the cache names for a lookup is used only when its `DT_SONAME` is the name looked up, the
//! name plus `.` and more (a development link), or absent. Otherwise the entry is skipped, the search
//! goes on and the skip is reported once (`LD_DEBUG=trust` shows it on standard error). A cache of
//! our own writer is bind-mounted over `/etc/ld.so.cache` in an unprivileged user and mount
//! namespace (the host's `/etc` is never changed); `-nostdlib` programs run on the built `ld.so`.
//!
//! Clause: s27_1_c_1_1 (the cache step of path search). Secure-start half (a library that group or
//! others can write is refused from the cache and from a default directory): the pure rule is
//! covered by `niji-trust`'s unit tests; an end-to-end secure start needs a set-group-ID program
//! with a mapped group, which a user namespace that can bind-mount cannot give, so it is not run
//! here (reported as a gap). Skips (with the reason) when `cc`, the product, user namespaces are
//! absent or the build is prefixed.
// ARCH(x86_64): the test programs are x86-64 assembly and system call numbers; the product is x86_64's.
#![cfg(target_arch = "x86_64")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, missing_docs)]

#[path = "../../core/tests/support/contain.rs"]
mod contain;
#[path = "../../core/tests/support/scratch.rs"]
mod scratch;
use scratch::Scratch;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use niji_ld::arch::{Arch, Native};
use niji_ld::cache::{self, Entry};

const PROG: &str = r#"
int x(void);
void start_c(void) {
    long r, code = x();
    __asm__ volatile("syscall" : "=a"(r) : "a"(231L), "D"(code) : "rcx", "r11", "memory");
    for (;;) {}
}
__asm__(".globl _start\n_start:\n\tand $-16, %rsp\n\tcall start_c\n\thlt\n");
"#;
const LIB: &str = "int x(void) { return V; }\n";
const FLAGS: [&str; 4] = ["-nostdlib", "-O1", "-fno-stack-protector", "-fcf-protection=none"];

fn target() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

fn cc(d: &Path, src: &str, v: i32, out: &str, args: &[String]) {
    let c = d.join(format!("{}.c", out.replace('/', "_")));
    std::fs::write(&c, src).unwrap();
    std::fs::create_dir_all(d.join(out).parent().unwrap()).unwrap();
    let o = Command::new("cc").current_dir(d).args(FLAGS).arg(format!("-DV={v}")).args(args).arg(&c).arg("-o").arg(out).output().unwrap();
    assert!(o.status.success(), "cc {out}: {}", String::from_utf8_lossy(&o.stderr));
}

/// A library `out` returning `v` from `x()`, with DT_SONAME `soname` (none when empty).
fn lib(d: &Path, v: i32, out: &str, soname: &str) -> String {
    let mut a = vec!["-shared".to_owned(), "-fPIC".to_owned()];
    if !soname.is_empty() {
        a.push(format!("-Wl,-soname,{soname}"));
    }
    cc(d, LIB, v, out, &a);
    d.join(out).to_str().unwrap().to_owned()
}

/// A program needing `needed` (found at link time in `link`, which holds a library of that name).
fn prog(d: &Path, ld: &Path, out: &str, link: &str, needed: &str) -> PathBuf {
    let a = ["-fPIE", "-pie", "-Wl,--no-as-needed"].map(str::to_owned).into_iter().chain([format!("-Wl,--dynamic-linker={}", ld.display()), format!("-L{}", d.join(link).display()), format!("-l:{needed}")]).collect::<Vec<_>>();
    cc(d, PROG, 0, out, &a);
    d.join(out)
}

/// The cache holding `rows` (key, path, configuration order).
fn cache_of(rows: &[(&str, &str, u32)]) -> Vec<u8> {
    let mut e: Vec<Entry<'_>> = rows.iter().map(|(k, p, o)| Entry { flags: <Native as Arch>::CACHE_FLAGS, key: k.as_bytes(), path: p.as_bytes(), hwcaps: None, order: *o }).collect();
    let len = cache::encoded_len(&e, b"niji").unwrap();
    let mut out = vec![0; len];
    assert_eq!(cache::write(&mut e, b"niji", &mut out), Ok(len));
    out
}

/// Run `prog` with `cache` over `/etc/ld.so.cache`.
fn run(prog: &Path, cache: &Path) -> Output {
    contain::user("unshare")
        .args(["-r", "-m", "sh", "-c", "mount --bind \"$1\" /etc/ld.so.cache && exec timeout 60 \"$2\"", "sh"])
        .arg(cache)
        .arg(prog)
        .env_remove("LD_LIBRARY_PATH")
        .env("LD_DEBUG", "trust")
        .output()
        .unwrap()
}

/// `ld.so --list prog` with `cache` over `/etc/ld.so.cache`.
fn list(ld: &Path, prog: &Path, cache: &Path) -> Output {
    contain::user("unshare")
        .args(["-r", "-m", "sh", "-c", "mount --bind \"$1\" /etc/ld.so.cache && exec timeout 60 \"$2\" --list \"$3\"", "sh"])
        .arg(cache)
        .arg(ld)
        .arg(prog)
        .env_remove("LD_LIBRARY_PATH")
        .env("LD_DEBUG", "trust")
        .output()
        .unwrap()
}

fn skipped(o: &Output) -> usize {
    String::from_utf8_lossy(&o.stderr).matches("soname does not match").count()
}

/// Clause s27_1_c_1_1: swapped entries bind nothing wrong (each name reports one skip and is not
/// found), a wrong entry ahead of the right one of the same name is skipped and the search goes
/// on, a development link and a library without a soname still resolve through the cache; an
/// honest cache resolves the same libraries.
#[test]
fn cache_binds_only_the_named_object() {
    let ld = target().join("niji").join(Native::INTERP);
    let userns = Command::new("unshare").args(["-r", "-m", "true"]).status().is_ok_and(|s| s.success());
    if !ld.exists() || !userns || option_env!("NIJI_PREFIX").is_some() || !Command::new("cc").arg("--version").output().is_ok_and(|o| o.status.success()) || !Path::new("/etc/ld.so.cache").exists() {
        return eprintln!("SKIP: needs the built product (unprefixed), cc, /etc/ld.so.cache and unprivileged user and mount namespaces");
    }
    let d = Scratch::dir_in(&std::fs::canonicalize(target()).unwrap(), "cache-binding");
    // Link-time copies carry the names the programs need; the installed files are elsewhere.
    for n in ["libswapa.so.1", "libswapb.so.1", "libpick.so.1", "libdev.so", "libnos.so", "libgood.so.1"] {
        lib(&d, 0, &format!("link/{n}"), if n == "libnos.so" { "" } else { n });
    }
    // The writer wants an entry's path to end with its key, so a swap is a link of that name to the other object.
    let (ra, rb) = (lib(&d, 31, "real/liba.so.1", "libswapa.so.1"), lib(&d, 32, "real/libb.so.1", "libswapb.so.1"));
    let link = |to: &str, at: &str| {
        let at = d.join(at);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(to, &at).unwrap();
        at.to_str().unwrap().to_owned()
    };
    let (a, b) = (link(&ra, "inst/a/libswapa.so.1"), link(&rb, "inst/a/libswapb.so.1"));
    let (swap_to_b, swap_to_a) = (link(&rb, "inst/s/libswapa.so.1"), link(&ra, "inst/s/libswapb.so.1"));
    let wrong = lib(&d, 1, "inst/wrong/libpick.so.1", "libother.so.1");
    let right = lib(&d, 22, "inst/right/libpick.so.1", "libpick.so.1");
    let dev_real = lib(&d, 23, "real/libdev.so.1", "libdev.so.1");
    let dev = link(&dev_real, "inst/libdev.so");
    let nos = lib(&d, 24, "inst/libnos.so", "");
    let good = lib(&d, 21, "inst/libgood.so.1", "libgood.so.1");
    let put = |name: &str, rows: &[(&str, &str, u32)]| {
        let p = d.join(name);
        std::fs::write(&p, cache_of(rows)).unwrap();
        // A cache that group or others can write is ignored whole (LOADER-FILES-TRUST): not the case under test.
        std::fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
        p
    };
    let swapped = put("swapped.cache", &[("libswapa.so.1", &swap_to_b, 0), ("libswapb.so.1", &swap_to_a, 0)]);
    let honest = put("honest.cache", &[("libswapa.so.1", &a, 0), ("libswapb.so.1", &b, 0)]);
    let pick = put("pick.cache", &[("libpick.so.1", &wrong, 0), ("libpick.so.1", &right, 1)]);
    let links = put("links.cache", &[("libdev.so", &dev, 0), ("libnos.so", &nos, 0), ("libgood.so.1", &good, 0)]);
    let swap_a = prog(&d, &ld, "p_swapa", "link", "libswapa.so.1");
    let swap_b = prog(&d, &ld, "p_swapb", "link", "libswapb.so.1");
    for (p, what) in [(&swap_a, "a"), (&swap_b, "b")] {
        let o = run(p, &swapped);
        assert_eq!(o.status.code(), Some(127), "swapped entry for {what} is not bound: {}", String::from_utf8_lossy(&o.stderr));
        assert_eq!(skipped(&o), 1, "swapped {what}: one report: {}", String::from_utf8_lossy(&o.stderr));
    }
    // The dependency list (`ld.so --list`) searches by its own path: the same guard, one report each.
    for (p, what) in [(&swap_a, "a"), (&swap_b, "b")] {
        let o = list(&ld, p, &swapped);
        assert_eq!(o.status.code(), Some(127), "--list: swapped entry for {what} is not bound: {}", String::from_utf8_lossy(&o.stderr));
        assert_eq!(skipped(&o), 1, "--list swapped {what}: one report: {}", String::from_utf8_lossy(&o.stderr));
    }
    let o = list(&ld, &swap_a, &honest);
    assert_eq!(o.status.code(), Some(0), "--list with an honest cache: {}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(skipped(&o), 0, "--list with an honest cache: nothing skipped");
    assert_eq!(run(&swap_a, &honest).status.code(), Some(31), "honest cache: a");
    assert_eq!(run(&swap_b, &honest).status.code(), Some(32), "honest cache: b");
    let o = run(&prog(&d, &ld, "p_pick", "link", "libpick.so.1"), &pick);
    // The cache answers a lookup with one entry (the first in its order); a skipped one sends the search on to
    // the default directories (none holds the name here), not to the cache's next entry.
    assert_eq!(o.status.code(), Some(127), "wrong entry skipped, the search went on: {}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(skipped(&o), 1, "one report for the skipped entry");
    for (n, want) in [("libdev.so", 23), ("libnos.so", 24), ("libgood.so.1", 21)] {
        let o = run(&prog(&d, &ld, &format!("p_{n}"), "link", n), &links);
        assert_eq!(o.status.code(), Some(want), "{n} resolves through the cache: {}", String::from_utf8_lossy(&o.stderr));
        assert_eq!(skipped(&o), 0, "{n}: nothing skipped");
    }
}
