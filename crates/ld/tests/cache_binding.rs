//! The cache's binding guard (LOADER-CACHE-SONAME, D-X.253, TRUSTED-FILES-DESIGN section 4): a
//! library the cache names for a lookup is used only when its `DT_SONAME` is the name looked up, the
//! name plus `.` and more (a development link), or absent. Otherwise the entry is skipped, the search
//! goes on and the skip is reported once (`LD_DEBUG=trust` shows it on standard error). A cache of
//! our own writer is bind-mounted over `/etc/ld.so.cache` in an unprivileged user and mount
//! namespace (the host's `/etc` is never changed); `-nostdlib` programs run on the built `ld.so`.
//!
//! Clause: s27_1_c_1_1 (the cache step of path search). Two tests: the plain cache binding, and
//! `secure_refusal_and_dlopen_binding`, which starts a set-group-ID program (secure start) in a
//! namespace that maps a range of ids and checks that a library group or others can write is
//! refused at the start, under `--list` and under `dlopen`. Each skips (with the reason) when `cc`,
//! the product or user namespaces are absent or the build is prefixed; the second also needs a
//! namespace that maps a range of ids (`setpriv`).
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

/// Run `argv` in a user and mount namespace that maps a range of group ids (so a set-group-ID file can
/// name a mapped group), with each of `binds` (source, target) bind-mounted in order (a bind over a
/// system directory goes last: it hides the tools). `sg`: a program made set-group-ID first (the
/// kernel then runs it in secure mode). `LD_DEBUG=trust` is set for the program alone.
fn ns(sg: Option<&Path>, binds: &[(&Path, &str)], argv: &[&Path]) -> Output {
    const SCRIPT: &str = "sg=$1; shift; [ \"$sg\" = - ] || { chgrp 1 \"$sg\" && chmod 2755 \"$sg\"; } || exit 125; \
                          while [ \"$1\" != -- ]; do mount --bind \"$1\" \"$2\" || exit 125; shift 2; done; shift; LD_DEBUG=trust exec \"$@\"";
    // The hang guard runs outside the namespace: a bind over a system directory hides its tools.
    let mut c = Command::new("timeout");
    c.arg("60").arg("setpriv").args(contain::USER_IDS).args(["sh", "-c", SCRIPT, "sh"]).arg(sg.unwrap_or(Path::new("-")));
    for (src, dst) in binds {
        c.arg(src).arg(dst);
    }
    c.arg("--").args(argv).env_remove("LD_LIBRARY_PATH").output().unwrap()
}

/// Run `prog` with `cache` over `/etc/ld.so.cache` and `over` (if any) over `/usr/lib`.
fn run(prog: &Path, cache: &Path, over: Option<&Path>) -> Output {
    let mut b = vec![(cache, "/etc/ld.so.cache")];
    b.extend(over.map(|o| (o, "/usr/lib")));
    ns(None, &b, &[prog])
}

/// `ld.so --list prog` with `cache` over `/etc/ld.so.cache`.
fn list(ld: &Path, prog: &Path, cache: &Path) -> Output {
    ns(None, &[(cache, "/etc/ld.so.cache")], &[ld, Path::new("--list"), prog])
}

fn skipped(o: &Output) -> usize {
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!err.contains("unknown"), "LD_DEBUG=trust is a known debug option: {err}");
    err.matches("soname does not match").count()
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
        let o = run(p, &swapped, None);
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
    assert_eq!(run(&swap_a, &honest, None).status.code(), Some(31), "honest cache: a");
    assert_eq!(run(&swap_b, &honest, None).status.code(), Some(32), "honest cache: b");
    let pick_p = prog(&d, &ld, "p_pick", "link", "libpick.so.1");
    let o = run(&pick_p, &pick, None);
    // The cache answers a lookup with one entry (the first in its order); a skipped one sends the search on to
    // the default directories (none holds the name here), not to the cache's next entry.
    assert_eq!(o.status.code(), Some(127), "wrong entry skipped, the search went on: {}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(skipped(&o), 1, "one report for the skipped entry");
    for (n, want) in [("libdev.so", 23), ("libnos.so", 24), ("libgood.so.1", 21)] {
        let o = run(&prog(&d, &ld, &format!("p_{n}"), "link", n), &links, None);
        assert_eq!(o.status.code(), Some(want), "{n} resolves through the cache: {}", String::from_utf8_lossy(&o.stderr));
        assert_eq!(skipped(&o), 0, "{n}: nothing skipped");
    }
    // Skipping an entry goes on to the default directories: the right object there answers (a refusal
    // that stopped the start instead would exit 127 too).
    lib(&d, 31, "dflt/libswapa.so.1", "libswapa.so.1");
    lib(&d, 22, "dflt/libpick.so.1", "libpick.so.1");
    for (p, c, want) in [(&swap_a, &swapped, 31), (&pick_p, &pick, 22)] {
        let o = run(p, c, Some(&d.join("dflt")));
        assert_eq!(o.status.code(), Some(want), "the default directory's object binds after the skip: {}", String::from_utf8_lossy(&o.stderr));
        assert_eq!(skipped(&o), 1, "one report for the skipped entry");
    }
}

const DL_SECURE: &str = r#"
#include <dlfcn.h>
int main(void) {
    void *w = dlopen("libdlw.so.1", RTLD_NOW), *o = dlopen("libdlok.so.1", RTLD_NOW);
    if (!o) return 1;
    return ((int (*)(void))dlsym(o, "x"))() + (w ? 100 : 0);
}
"#;
const DL_CACHE: &str = r#"
#include <dlfcn.h>
int main(void) {
    if (dlopen("libfoo.so.1", RTLD_NOW)) return 2;
    if (dlopen("libqux.so.1", RTLD_NOW)) return 4;
    void *g = dlopen("libgood.so.1", RTLD_NOW);
    return g ? ((int (*)(void))dlsym(g, "x"))() : 3;
}
"#;

/// A program (C source `src`, linked with libniji's C library) needing `needs` (link-time copies in `link`).
fn cprog(d: &Path, ld: &Path, niji: &Path, out: &str, src: &str, needs: &[&str]) -> PathBuf {
    let mut a: Vec<String> = ["-fPIE", "-pie", "-Wl,--no-as-needed"].map(str::to_owned).to_vec();
    a.extend([format!("-Wl,--dynamic-linker={}", ld.display()), niji.join("niji-crt1.o").display().to_string(), format!("-L{}", d.join("link").display())]);
    a.extend(needs.iter().map(|n| format!("-l:{n}")));
    a.extend([format!("-L{}", niji.display()), "-l:libc.so.6".to_owned(), ld.display().to_string()]);
    cc(d, src, 0, out, &a);
    d.join(out)
}

/// A directory `name` holding libraries (file, value, mode), each with its file name as `DT_SONAME`.
fn dir_of(d: &Path, name: &str, files: &[(&str, i32, u32)]) -> PathBuf {
    for (f, v, mode) in files {
        let p = lib(d, *v, &format!("{name}/{f}"), f);
        std::fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(*mode)).unwrap();
    }
    d.join(name)
}

/// Clause s27_1_c_1_1 (search by name through the cache and the default directories), the secure
/// half (TRUSTED-FILES-DESIGN section 4, owner ruling 12-09): a set-group-ID start (`AT_SECURE`, in a
/// namespace that maps a group) refuses a library that group or others can write from the cache,
/// from a default directory and as a pinned name, at start and under `dlopen`; the same objects bind
/// in a plain start. A cache entry's object that is already loaded under another name is not bound
/// to the name by `dlopen`. Skips (with the reason) when the products, `cc` or the namespaces are absent.
#[test]
fn secure_refusal_and_dlopen_binding() {
    let niji = target().join("niji");
    let ld = niji.join(Native::INTERP);
    let mapped = Command::new("setpriv").args(contain::USER_IDS).arg("true").status().is_ok_and(|s| s.success());
    if !ld.exists() || !niji.join("libc.so.6").exists() || !niji.join("niji-crt1.o").exists() || !mapped || option_env!("NIJI_PREFIX").is_some() || option_env!("NIJI_LIBDIR").is_some() || !Command::new("cc").arg("--version").output().is_ok_and(|o| o.status.success()) || !Path::new("/etc/ld.so.cache").exists() {
        return eprintln!("SKIP: needs the built product (unprefixed), cc, /etc/ld.so.cache and a user namespace that maps a range of ids");
    }
    let (niji, ld) = (std::fs::canonicalize(&niji).unwrap(), std::fs::canonicalize(&ld).unwrap());
    let d = Scratch::dir_in(&std::fs::canonicalize(target()).unwrap(), "cache-secure");
    let put = |name: &str, rows: &[(&str, &str, u32)]| {
        let p = d.join(name);
        std::fs::write(&p, cache_of(rows)).unwrap();
        std::fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
        p
    };
    let unrelated = put("unrelated.cache", &[("libunrelated.so.1", "/nonexistent/libunrelated.so.1", 0)]);
    // A secure run of a copy of `p`, and a plain run of `p`, each over `binds`.
    let both = |p: &Path, binds: &[(&Path, &str)]| {
        let sg = PathBuf::from(format!("{}.sg", p.display()));
        std::fs::copy(p, &sg).unwrap();
        (ns(Some(&sg), binds, &[&sg]), ns(None, binds, &[p]))
    };
    for n in ["libsd.so.1", "libm.so.6", "libcsh.so.1", "libbar.so.1"] {
        lib(&d, 0, &format!("link/{n}"), n);
    }
    // Default directory and pinned name: refused in the secure run when group-writable.
    for (n, want) in [("libsd.so.1", 41), ("libm.so.6", 42)] {
        let p = prog(&d, &ld, &format!("p_{n}"), "link", n);
        let (w, ok) = (dir_of(&d, &format!("w_{n}"), &[(n, want, 0o775)]), dir_of(&d, &format!("ok_{n}"), &[(n, want, 0o755)]));
        fn at<'a>(u: &'a Path, dir: &'a Path) -> [(&'a Path, &'static str); 2] {
            [(u, "/etc/ld.so.cache"), (dir, "/usr/lib")]
        }
        let (sec, plain) = both(&p, &at(&unrelated, &w));
        assert_eq!(sec.status.code(), Some(127), "secure: group-writable {n} from a default directory is refused: {}", String::from_utf8_lossy(&sec.stderr));
        assert_eq!(plain.status.code(), Some(want), "plain: the same {n} binds: {}", String::from_utf8_lossy(&plain.stderr));
        let (sec, _) = both(&p, &at(&unrelated, &ok));
        assert_eq!(sec.status.code(), Some(want), "secure: {n} not writable binds: {}", String::from_utf8_lossy(&sec.stderr));
    }
    // The cache's answer: refused in the secure run when group-writable.
    let p = prog(&d, &ld, "p_csh", "link", "libcsh.so.1");
    let (w, ok) = (dir_of(&d, "inst_w", &[("libcsh.so.1", 43, 0o775)]), dir_of(&d, "inst_ok", &[("libcsh.so.1", 43, 0o755)]));
    let at = |tag: &str, dir: &Path| put(&format!("csh_{tag}.cache"), &[("libcsh.so.1", dir.join("libcsh.so.1").to_str().unwrap(), 0)]);
    let (cw, cok) = (at("w", &w), at("ok", &ok));
    let (sec, plain) = both(&p, &[(cw.as_path(), "/etc/ld.so.cache")]);
    assert_eq!(sec.status.code(), Some(127), "secure: group-writable library from the cache is refused: {}", String::from_utf8_lossy(&sec.stderr));
    assert_eq!(plain.status.code(), Some(43), "plain: the same library binds: {}", String::from_utf8_lossy(&plain.stderr));
    let (sec, _) = both(&p, &[(cok.as_path(), "/etc/ld.so.cache")]);
    assert_eq!(sec.status.code(), Some(43), "secure: a library not writable binds from the cache: {}", String::from_utf8_lossy(&sec.stderr));
    // The dependency list (`ld.so --list`) of a secure loader refuses it too.
    let ld_sg = d.join("ld.sg");
    std::fs::copy(&ld, &ld_sg).unwrap();
    let (sec, plain) = (ns(Some(&ld_sg), &[(cw.as_path(), "/etc/ld.so.cache")], &[&ld_sg, Path::new("--list"), &p]), list(&ld, &p, &cw));
    assert_eq!(plain.status.code(), Some(0), "plain --list binds: {}", String::from_utf8_lossy(&plain.stderr));
    assert_eq!(sec.status.code(), Some(127), "secure --list refuses the writable library: {}", String::from_utf8_lossy(&sec.stderr));
    // dlopen by name from a default directory, in a program on libniji's C library (the directory holds a copy of it).
    let with_libc = |name: &str, files: &[(&str, i32, u32)]| {
        let dir = dir_of(&d, name, files);
        std::fs::copy(niji.join("libc.so.6"), dir.join("libc.so.6")).unwrap();
        std::fs::set_permissions(dir.join("libc.so.6"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        dir
    };
    let dl = with_libc("dl_secure", &[("libdlw.so.1", 45, 0o775), ("libdlok.so.1", 44, 0o755)]);
    let p = cprog(&d, &ld, &niji, "p_dlsecure", DL_SECURE, &[]);
    let (sec, plain) = both(&p, &[(unrelated.as_path(), "/etc/ld.so.cache"), (dl.as_path(), "/usr/lib")]);
    assert_eq!(sec.status.code(), Some(44), "secure dlopen: the writable library is refused, the other binds: {}", String::from_utf8_lossy(&sec.stderr));
    assert_eq!(plain.status.code(), Some(144), "plain dlopen binds both: {}", String::from_utf8_lossy(&plain.stderr));
    // dlopen of a name whose cache entry is the file of an object loaded under another name.
    let bar = with_libc("dl_cache", &[("libbar.so.1", 32, 0o755)]);
    let good = lib(&d, 21, "inst/libgood.so.1", "libgood.so.1");
    let foo = d.join("inst/foo/libfoo.so.1");
    std::fs::create_dir_all(foo.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(bar.join("libbar.so.1"), &foo).unwrap();
    // And one whose object is not loaded yet but is named otherwise.
    let qux = d.join("inst/qux/libqux.so.1");
    std::fs::create_dir_all(qux.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(lib(&d, 5, "real/libother.so.1", "libother.so.1"), &qux).unwrap();
    let c = put("dl.cache", &[("libfoo.so.1", foo.to_str().unwrap(), 0), ("libqux.so.1", qux.to_str().unwrap(), 0), ("libgood.so.1", &good, 0)]);
    let p = cprog(&d, &ld, &niji, "p_dlcache", DL_CACHE, &["libbar.so.1"]);
    let o = ns(None, &[(c.as_path(), "/etc/ld.so.cache"), (bar.as_path(), "/usr/lib")], &[&p]);
    assert_eq!(o.status.code(), Some(21), "dlopen does not give the loaded object's handle for another name: {}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(skipped(&o), 2, "one report for each entry: {}", String::from_utf8_lossy(&o.stderr));
}
