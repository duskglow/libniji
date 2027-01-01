// Specified from spec §27 (all 19 clauses specified).
// Specify a test by replacing its stub with a real #[test] fn of the SAME NAME (see crates/spectest).
// Once a file contains specified tests, `cargo xtask stubs` stops rewriting it and only checks coverage.

//! Clause tests for spec §27 (19 clauses).
//! The dlopen and dlsym clauses are checked by dynamic-link conformance programs
//! (`conformance/run.sh`) and focused dynamic programs built against
//! `target/niji/libc.so.6` and `target/niji/ld-linux-x86-64.so.2`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects, missing_docs)]

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "support/scratch.rs"]
mod scratch;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Build and run dynamic-link conformance programs (`conformance/run.sh`); its output.
fn conformance(names: &[&str]) -> String {
    static RUNNER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = RUNNER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = root();
    let products = ["target/niji/libc.so.6", "target/niji/ld-linux-x86-64.so.2"];
    assert!(products.iter().all(|p| root.join(p).exists()), "the products are missing: run `cargo xtask so` (`cargo xtask test` does)");
    let o = Command::new("sh").arg(root.join("conformance/run.sh")).args(names).output().unwrap();
    let out = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(o.status.success(), "{out}");
    out
}

/// Asserts that `name` ran as a full program, not pending: run.sh (whose success [`conformance`]
/// checks) passed both the reference's run and libniji's.
fn assert_not_pending(out: &str, name: &str) {
    let line = format!("conformance: PENDING {name} ");
    assert!(!out.lines().any(|l| l.starts_with(&line)), "{name} is still reported pending:\n{out}");
}

/// Retag `DT_SONAME` on a copy of `libc.so.6` in `dir` so a test program binds it by exact path,
/// leaving `LD_LIBRARY_PATH` free for path-search tests.
fn libc_by_path(niji: &Path, dir: &Path) -> PathBuf {
    let mut so = std::fs::read(niji.join("libc.so.6")).expect("libc.so.6");
    let word = |b: &[u8], at: usize, n: usize| b[at..at + n].iter().rev().fold(0usize, |v, &x| (v << 8) | usize::from(x));
    let (phoff, phentsize, phnum) = (word(&so, 0x20, 8), word(&so, 0x36, 2), word(&so, 0x38, 2));
    let ph = (0..phnum).map(|i| phoff + i * phentsize).find(|&p| word(&so, p, 4) == 2).expect("PT_DYNAMIC");
    let (off, len) = (word(&so, ph + 8, 8), word(&so, ph + 32, 8));
    let at = (off..off + len).step_by(16).find(|&o| word(&so, o, 8) == 14).expect("DT_SONAME");
    so[at..at + 8].copy_from_slice(&0x6fff_fdf8u64.to_le_bytes());
    let out = dir.join("libc-clause.so");
    std::fs::write(&out, &so).unwrap();
    out
}

/// Compile a helper shared object into `out`.
fn build_so(out: &Path, src: &str, extra: &[&str]) {
    let c = out.with_extension("c");
    std::fs::write(&c, src).unwrap();
    let o = Command::new("cc")
        .args(["-std=gnu17", "-O1", "-fPIC", "-shared", "-nostdlib", "-fno-stack-protector", "-fcf-protection=none"])
        .arg(&c)
        .args(extra)
        .arg("-o")
        .arg(out)
        .output()
        .unwrap();
    assert!(o.status.success(), "build_so {}: {}", out.display(), String::from_utf8_lossy(&o.stderr));
}

/// Compile a dynamic test executable against libniji's `ld.so` and `libc_path`.
fn build_exe(niji: &Path, libc_path: &Path, out: &Path, src: &str, extra: &[&str]) {
    let c = out.with_extension("c");
    std::fs::write(&c, src).unwrap();
    let o = Command::new("cc")
        .args(["-std=gnu17", "-O1", "-nostdlib", "-fno-builtin", "-fno-stack-protector", "-fcf-protection=none"])
        .arg(format!("-Wl,--dynamic-linker={}", niji.join("ld-linux-x86-64.so.2").display()))
        .arg(niji.join("niji-crt1.o"))
        .arg(&c)
        .args(extra)
        .arg(libc_path)
        .arg("-lgcc")
        .arg("-o")
        .arg(out)
        .output()
        .unwrap();
    assert!(o.status.success(), "build_exe {}: {}", out.display(), String::from_utf8_lossy(&o.stderr));
}

/// §27.1 Contract: **`dlopen(path, mode)`** loads an ELF shared object and its dependencies into the process and runs their constructors. It returns a handle, and repeated opens are reference-counted.
#[test]
fn s27_1_c_1() {
    let niji = root().join("target/niji").canonicalize().expect("target/niji");
    let dir = scratch::Scratch::dir("s27_1_c_1");
    let libc = libc_by_path(&niji, &dir);
    let dep = dir.join("libdep.so");
    let top = dir.join("libtop.so");
    build_so(&dep, r#"
extern void record(int);
__attribute__((constructor)) static void c(void) { record(1); }
__attribute__((destructor)) static void d(void) { record(4); }
int dep_val(void) { return 10; }
"#, &[]);
    build_so(&top, r#"
extern void record(int);
extern int dep_val(void);
__attribute__((constructor)) static void c(void) { record(2); }
__attribute__((destructor)) static void d(void) { record(3); }
int top_val(void) { return dep_val() + 5; }
"#, &[dep.to_str().unwrap()]);
    let exe = dir.join("prog");
    build_exe(&niji, &libc, &exe, r#"
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stddef.h>
static int logv[16], nlog;
void record(int v) { if (nlog < 16) logv[nlog++] = v; }
int main(int argc, char **argv) {
    if (argc < 2) return 1;
    void *h1 = dlopen(argv[1], RTLD_NOW);
    if (!h1) return 2;
    if (nlog != 2 || logv[0] != 1 || logv[1] != 2) return 3;
    int (*f)(void) = (int (*)(void))dlsym(h1, "top_val");
    if (!f || f() != 15) return 4;
    void *h2 = dlopen(argv[1], RTLD_NOW);
    if (h2 != h1 || nlog != 2) return 5;
    if (dlclose(h1) != 0) return 6;
    if (nlog != 2) return 7;
    if (dlopen(argv[1], RTLD_NOW | RTLD_NOLOAD) != h1) return 8;
    if (dlclose(h1) != 0 || dlclose(h2) != 0) return 9;
    if (nlog != 4 || logv[2] != 3 || logv[3] != 4) return 10;
    if (dlopen(argv[1], RTLD_NOW | RTLD_NOLOAD) != NULL) return 11;
    return 0;
}
"#, &["-Wl,--export-dynamic"]);
    let o = Command::new(&exe).arg(&top).output().unwrap();
    assert!(o.status.success(), "s27_1_c_1 failed {:?}: {}", o.status, String::from_utf8_lossy(&o.stderr));
}

/// §27.1 Contract: **Path search** applies when `path` contains no slash: `DT_RPATH`, `LD_LIBRARY_PATH`, `DT_RUNPATH`, `/etc/ld.so.cache`, then the default directories.
#[test]
fn s27_1_c_1_1() {
    let out = conformance(&["s27_dlinfo"]);
    assert_not_pending(&out, "s27_dlinfo");
    let niji = root().join("target/niji").canonicalize().expect("target/niji");
    let dir = scratch::Scratch::dir("s27_1_c_1_1");
    let libc = libc_by_path(&niji, &dir);
    let d_rpath = dir.join("rpath");
    let d_env = dir.join("env");
    let d_run = dir.join("run");
    for d in [&d_rpath, &d_env, &d_run] {
        std::fs::create_dir_all(d).unwrap();
    }
    build_so(&d_rpath.join("libpick.so"), "int pick(void) { return 1; }\n", &[]);
    build_so(&d_env.join("libpick.so"), "int pick(void) { return 2; }\n", &[]);
    build_so(&d_run.join("libpick.so"), "int pick(void) { return 3; }\n", &[]);
    let src = r#"
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
int main(int argc, char **argv) {
    if (argc < 2) return 1;
    int want = atoi(argv[1]);
    void *h = dlopen("libpick.so", RTLD_NOW);
    if (!h) return 2;
    int (*f)(void) = (int (*)(void))dlsym(h, "pick");
    if (!f || f() != want) return 3;
    dlclose(h);
    return 0;
}
"#;
    let exe_run = dir.join("prog-run");
    build_exe(&niji, &libc, &exe_run, src, &[&format!("-Wl,-rpath,{}", d_run.display()), "-Wl,--enable-new-dtags"]);
    let o = Command::new(&exe_run).arg("2").env("LD_LIBRARY_PATH", &d_env).output().unwrap();
    assert!(o.status.success(), "LD_LIBRARY_PATH over DT_RUNPATH failed {:?}: {}", o.status, String::from_utf8_lossy(&o.stderr));
    let o = Command::new(&exe_run).arg("3").env_remove("LD_LIBRARY_PATH").output().unwrap();
    assert!(o.status.success(), "DT_RUNPATH alone failed {:?}: {}", o.status, String::from_utf8_lossy(&o.stderr));

    let exe_rpath = dir.join("prog-rpath");
    build_exe(&niji, &libc, &exe_rpath, src, &[&format!("-Wl,-rpath,{}", d_rpath.display()), "-Wl,--disable-new-dtags"]);
    let o = Command::new(&exe_rpath).arg("1").env("LD_LIBRARY_PATH", &d_env).output().unwrap();
    assert!(o.status.success(), "DT_RPATH over LD_LIBRARY_PATH failed {:?}: {}", o.status, String::from_utf8_lossy(&o.stderr));
}

/// §27.1 Contract: **Modes:** `RTLD_LAZY`/`RTLD_NOW` (binding time), `RTLD_GLOBAL`/`RTLD_LOCAL` (symbol visibility to later loads), `RTLD_NODELETE`, `RTLD_NOLOAD` (only return an existing handle), `RTLD_DEEPBIND` (prefer the object's own symbols).
#[test]
fn s27_1_c_1_2() {
    let out = conformance(&["s27_dlopen_failures"]);
    assert_not_pending(&out, "s27_dlopen_failures");
    let niji = root().join("target/niji").canonicalize().expect("target/niji");
    let dir = scratch::Scratch::dir("s27_1_c_1_2");
    let libc = libc_by_path(&niji, &dir);
    let lib_lazy = dir.join("liblazy.so");
    let lib_vis = dir.join("libvis.so");
    let lib_nd = dir.join("libnd.so");
    let lib_deep = dir.join("libdeep.so");
    build_so(&lib_lazy, "extern int missing_lazy_fn(void); int ok_fn(void) { return 7; } int bad_fn(void) { return missing_lazy_fn(); }\n", &[]);
    build_so(&lib_vis, "int vis_sym(void) { return 42; }\n", &[]);
    build_so(&lib_nd, "extern int nd_dtor; __attribute__((destructor)) static void d(void) { nd_dtor++; } int nd_fn(void) { return 9; }\n", &[]);
    build_so(&lib_deep, "int __attribute__((noinline)) collide(void) { return 200; } int call_collide(void) { return collide(); }\n", &[]);
    let exe = dir.join("prog");
    build_exe(&niji, &libc, &exe, r#"
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stddef.h>
int nd_dtor = 0;
int collide(void) { return 100; }
int main(int argc, char **argv) {
    if (argc < 5) return 1;
    if (dlopen(argv[1], RTLD_NOW) != NULL) return 2;
    void *hl = dlopen(argv[1], RTLD_LAZY);
    if (!hl) return 3;
    int (*ok)(void) = (int (*)(void))dlsym(hl, "ok_fn");
    if (!ok || ok() != 7) return 4;
    dlclose(hl);

    if (dlopen(argv[2], RTLD_NOW | RTLD_NOLOAD) != NULL) return 5;
    void *hv = dlopen(argv[2], RTLD_NOW | RTLD_LOCAL);
    if (!hv) return 6;
    if (dlsym(RTLD_DEFAULT, "vis_sym") != NULL) return 7;
    if (dlopen(argv[2], RTLD_NOW | RTLD_NOLOAD | RTLD_GLOBAL) != hv) return 8;
    int (*vs)(void) = (int (*)(void))dlsym(RTLD_DEFAULT, "vis_sym");
    if (!vs || vs() != 42) return 9;
    dlclose(hv);
    dlclose(hv);

    void *hn = dlopen(argv[3], RTLD_NOW | RTLD_NODELETE);
    if (!hn || dlclose(hn) != 0 || nd_dtor != 0) return 10;
    if (dlopen(argv[3], RTLD_NOW | RTLD_NOLOAD) != hn) return 11;

    void *hd = dlopen(argv[4], RTLD_NOW | RTLD_LOCAL | RTLD_DEEPBIND);
    if (!hd) return 12;
    int (*cc)(void) = (int (*)(void))dlsym(hd, "call_collide");
    if (!cc || cc() != 200) return 13;
    dlclose(hd);
    return 0;
}
"#, &["-Wl,--export-dynamic"]);
    let o = Command::new(&exe).args([&lib_lazy, &lib_vis, &lib_nd, &lib_deep]).output().unwrap();
    assert!(o.status.success(), "s27_1_c_1_2 failed {:?}: {}", o.status, String::from_utf8_lossy(&o.stderr));
}

/// §27.1 Contract: **`dlopen(NULL)`** returns the global scope.
#[test]
fn s27_1_c_1_3() {
    let out = conformance(&["s27_dlsym_handles"]);
    assert_not_pending(&out, "s27_dlsym_handles");
    assert!(out.lines().any(|l| l == "conformance: 1 passed, 0 failed"), "s27_dlsym_handles did not pass on both:\n{out}");
}

/// §27.1 Contract: **`dlmopen(lmid, ...)`** loads into a separate *link-map namespace* (`LM_ID_NEWLM`), giving an isolated copy of the libraries.
#[test]
fn s27_1_c_2() {
    let niji = root().join("target/niji").canonicalize().expect("target/niji");
    let dir = scratch::Scratch::dir("s27_1_c_2");
    let libc = libc_by_path(&niji, &dir);
    let lib_a = dir.join("libnsa.so");
    let lib_b = dir.join("libnsb.so");
    build_so(&lib_a, "static int x = 0; int bump_a(void) { return ++x; }\n", &[]);
    build_so(&lib_b, "extern int bump_a(void); int bump_via_b(void) { return bump_a() + 100; }\n", &[lib_a.to_str().unwrap()]);
    let exe = dir.join("prog");
    build_exe(&niji, &libc, &exe, r#"
#define _GNU_SOURCE
#include <dlfcn.h>
int main(int argc, char **argv) {
    if (argc < 3) return 1;
    void *hb0 = dlopen(argv[2], RTLD_NOW);
    void *hb1 = dlmopen(LM_ID_NEWLM, argv[2], RTLD_NOW);
    if (!hb0 || !hb1 || hb0 == hb1) return 2;
    Lmid_t id0 = -1, id1 = -1;
    if (dlinfo(hb0, RTLD_DI_LMID, &id0) != 0 || id0 != LM_ID_BASE) return 3;
    if (dlinfo(hb1, RTLD_DI_LMID, &id1) != 0 || id1 == LM_ID_BASE) return 4;
    int (*f0)(void) = (int (*)(void))dlsym(hb0, "bump_via_b");
    int (*f1)(void) = (int (*)(void))dlsym(hb1, "bump_via_b");
    if (!f0 || !f1 || f0 == f1) return 5;
    if (f0() != 101 || f0() != 102 || f1() != 101) return 6;
    void *ha1 = dlmopen(id1, argv[1], RTLD_NOW);
    if (!ha1) return 7;
    int (*a1)(void) = (int (*)(void))dlsym(ha1, "bump_a");
    if (!a1 || a1() != 2 || f1() != 103) return 8;
    if (dlclose(ha1) != 0 || dlclose(hb1) != 0 || dlclose(hb0) != 0) return 9;
    return 0;
}
"#, &[]);
    let o = Command::new(&exe).args([&lib_a, &lib_b]).output().unwrap();
    assert!(o.status.success(), "s27_1_c_2 failed {:?}: {}", o.status, String::from_utf8_lossy(&o.stderr));
}

/// §27.1 Contract: **`dlsym(handle, name)`** returns the address of a symbol. The special handles are `RTLD_DEFAULT` (global lookup order) and `RTLD_NEXT` (the next occurrence after the caller's object, for interposition). **`dlvsym`** requests a specific symbol version.
///
/// `s27_dlsym_handles`: RTLD_DEFAULT and RTLD_NEXT through two helpers, dlvsym, and the dlerror
/// texts of the failing lookups. Passes under the reference and under libniji's ld.so.
#[test]
fn s27_1_c_3() {
    let out = conformance(&["s27_dlsym_handles"]);
    assert_not_pending(&out, "s27_dlsym_handles");
}

/// §27.1 Contract: **`dlclose`** decrements the reference count. At zero, it runs destructors and unmaps the object, unless the object is `NODELETE` or has unique symbols or TLS in use.
#[test]
fn s27_1_c_4() {
    let niji = root().join("target/niji").canonicalize().expect("target/niji");
    let dir = scratch::Scratch::dir("s27_1_c_4");
    let libc = libc_by_path(&niji, &dir);
    let lib_plain = dir.join("libplain.so");
    let lib_df1 = dir.join("libdf1nd.so");
    build_so(&lib_plain, "extern int plain_dtor; __attribute__((destructor)) static void d(void) { plain_dtor++; } int plain_fn(void) { return 5; }\n", &[]);
    build_so(&lib_df1, "extern int df1_dtor; __attribute__((destructor)) static void d(void) { df1_dtor++; } int df1_fn(void) { return 6; }\n", &["-Wl,-z,nodelete"]);
    let exe = dir.join("prog");
    build_exe(&niji, &libc, &exe, r#"
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stddef.h>
int plain_dtor = 0;
int df1_dtor = 0;
int main(int argc, char **argv) {
    if (argc < 3) return 1;
    void *h1 = dlopen(argv[1], RTLD_NOW);
    void *h2 = dlopen(argv[1], RTLD_NOW);
    if (!h1 || h1 != h2) return 2;
    void *sym = dlsym(h1, "plain_fn");
    if (!sym) return 3;
    Dl_info info;
    if (dladdr(sym, &info) == 0) return 4;
    if (dlclose(h1) != 0 || plain_dtor != 0) return 5;
    if (dlclose(h2) != 0 || plain_dtor != 1) return 6;
    if (dlopen(argv[1], RTLD_NOW | RTLD_NOLOAD) != NULL) return 7;
    if (dladdr(sym, &info) != 0) return 8;

    void *hd = dlopen(argv[2], RTLD_NOW);
    if (!hd || dlclose(hd) != 0 || df1_dtor != 0) return 9;
    if (dlopen(argv[2], RTLD_NOW | RTLD_NOLOAD) != hd) return 10;
    return 0;
}
"#, &["-Wl,--export-dynamic"]);
    let o = Command::new(&exe).args([&lib_plain, &lib_df1]).output().unwrap();
    assert!(o.status.success(), "s27_1_c_4 failed {:?}: {}", o.status, String::from_utf8_lossy(&o.stderr));
}

/// §27.1 Contract: **`dlerror()`** returns a Text describing the last failure on this thread, and clears it. It returns `NULL` if there was no error. ⚑ HIST: this is yet another error channel. `dlsym` returning `NULL` is ambiguous for symbols whose value is 0, so callers must check `dlerror`.
///
/// `s27_dlerror_threads` (spec/behaviour/dynlink.md probe P-6): the text once, then NULL; a
/// successful `dlsym` clears it; 1000 lock-step rounds of two threads, each reading only its own
/// failure (never the other's), a thread created while another's text is pending reading NULL, the
/// main thread's text kept across both; and 2000 threads that fail and exit adding less than
/// 2 MiB to the address space (a thread's text goes with it). Checked on the reference and on
/// libniji's loader.
#[test]
fn s27_1_c_5() {
    let out = conformance(&["s27_dlerror_threads"]);
    assert_not_pending(&out, "s27_dlerror_threads");
    assert!(out.lines().any(|l| l == "conformance: 1 passed, 0 failed"), "s27_dlerror_threads did not pass on both:\n{out}");
}

/// §27.1 Contract: **`dladdr(addr, &info)`** / **`dladdr1`** map an address to its object and nearest symbol.
///
/// `s27_dladdr`: a helper with a fixed symbol layout (gaps, a size-0 symbol, equal starts,
/// overlapping symbols, an IFUNC), the program and libc; `dladdr1` with `RTLD_DL_SYMENT` and
/// `RTLD_DL_LINKMAP`; addresses no object holds; a backtrace through the helper. Checked on the
/// reference and on libniji's loader.
#[test]
fn s27_1_c_6() {
    let out = conformance(&["s27_dladdr"]);
    assert!(out.lines().any(|l| l == "conformance: 1 passed, 0 failed"), "s27_dladdr did not pass on both:\n{out}");
    assert_not_pending(&out, "s27_dladdr");
}

/// §27.1 Contract: **`dlinfo(handle, request, arg)`** queries a handle: its link map, origin, search paths, TLS module ID and block, and namespace.
///
/// `s27_dlinfo`: `RTLD_DI_LMID`, `LINKMAP`, `ORIGIN`, `TLS_MODID` (the id `__tls_get_addr`
/// takes), `TLS_DATA` (in two threads), `PHDR` (against the file's headers), `SERINFOSIZE` and
/// `SERINFO` (`DT_RPATH`, `LD_LIBRARY_PATH`, `DT_RUNPATH`), and the unsupported requests' text.
/// Checked on the reference and on libniji's loader.
#[test]
fn s27_1_c_7() {
    let out = conformance(&["s27_dlinfo"]);
    assert!(out.lines().any(|l| l == "conformance: 1 passed, 0 failed"), "s27_dlinfo did not pass on both:\n{out}");
    assert_not_pending(&out, "s27_dlinfo");
}

/// §27.1 Contract: **`dl_iterate_phdr(cb, data)`** calls `cb` for each loaded object, with its load address and program headers. The loader lock is held during the callback.
///
/// `s27_dynamic_address_entries`: the dynamic array the listed program
/// headers lead to, for the program, a start-time library, a `dlopen`ed one and every other
/// listed object but the vDSO: its address entries (`DT_STRTAB`, `DT_SYMTAB`, the hash tables,
/// ...) are run-time addresses inside the object, already in constructors, the same array as
/// `_DYNAMIC` and `l_ld`, and `DT_RUNPATH` / `DT_NEEDED` strings read through `DT_STRTAB`. The
/// lock and the concurrent readers: `crates/ld/tests/dlopen_concurrent.rs`, `dlclose.rs`.
#[test]
fn s27_1_c_8() {
    let out = conformance(&["s27_dynamic_address_entries"]);
    assert!(out.lines().any(|l| l == "conformance: 1 passed, 0 failed"), "s27_dynamic_address_entries did not pass on both:\n{out}");
    assert_not_pending(&out, "s27_dynamic_address_entries");
}

/// §27.1 Contract: **`_dl_find_object(pc, &res)`** (2.35) finds an object and its `PT_GNU_EH_FRAME` for a program counter without taking locks. It exists for unwinders.
#[test]
fn s27_1_c_9() {
    conformance(&["s27_dl_find_object", "s27_static_pie_load_offset"]);
    let niji = root().join("target/niji").canonicalize().expect("target/niji");
    let dir = scratch::Scratch::dir("s27_1_c_9");
    let libc = libc_by_path(&niji, &dir);
    let lib = dir.join("libeh.so");
    build_so(&lib, "int eh_fn(int x) { return x + 1; }\n", &["-funwind-tables", "-Wl,--eh-frame-hdr"]);
    let exe = dir.join("prog");
    build_exe(&niji, &libc, &exe, r#"
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
int main(int argc, char **argv) {
    if (argc < 2) return 1;
    struct dl_find_object r;
    if (_dl_find_object((void *)main, &r) != 0) { fprintf(stderr, "main not found\n"); return 2; }
    if ((uintptr_t)main < (uintptr_t)r.dlfo_map_start || (uintptr_t)main >= (uintptr_t)r.dlfo_map_end) { fprintf(stderr, "main out of map range\n"); return 3; }
    if (!r.dlfo_eh_frame) { fprintf(stderr, "main eh_frame null\n"); return 4; }
    void *h = dlopen(argv[1], RTLD_NOW);
    if (!h) { fprintf(stderr, "dlopen failed: %s\n", dlerror()); return 5; }
    void *fn = dlsym(h, "eh_fn");
    if (!fn || _dl_find_object(fn, &r) != 0) { fprintf(stderr, "eh_fn not found\n"); return 6; }
    if ((uintptr_t)fn < (uintptr_t)r.dlfo_map_start || (uintptr_t)fn >= (uintptr_t)r.dlfo_map_end) { fprintf(stderr, "eh_fn out of map range\n"); return 7; }
    if ((void *)r.dlfo_link_map != h || !r.dlfo_eh_frame) { fprintf(stderr, "eh_fn link_map=%p h=%p eh=%p\n", (void *)r.dlfo_link_map, h, r.dlfo_eh_frame); return 8; }
    if (_dl_find_object((void *)main, &r) != 0 || !r.dlfo_link_map || !r.dlfo_eh_frame) { fprintf(stderr, "main after dlopen link_map=%p eh=%p\n", (void *)r.dlfo_link_map, r.dlfo_eh_frame); return 9; }
    dlclose(h);
    if (_dl_find_object(fn, &r) != -1) { fprintf(stderr, "closed eh_fn still found\n"); return 10; }
    int stack_var = 0;
    if (_dl_find_object(&stack_var, &r) != -1 || _dl_find_object(NULL, &r) != -1) { fprintf(stderr, "stack/null found\n"); return 11; }
    return 0;
}
"#, &["-funwind-tables", "-Wl,--eh-frame-hdr"]);
    let o = Command::new(&exe).arg(&lib).output().unwrap();
    assert!(o.status.success(), "s27_1_c_9 failed {:?}: {}", o.status, String::from_utf8_lossy(&o.stderr));
}

/// §27.1 Guarantees: Symbol resolution follows ELF rules (global scope order, symbol versioning, `STB_GNU_UNIQUE`, IFUNC resolvers run at bind time). Constructors run in dependency order.
#[test]
fn s27_1_g_0() {
    let out = conformance(&["s27_dlsym_handles"]);
    assert_not_pending(&out, "s27_dlsym_handles");
    let niji = root().join("target/niji").canonicalize().expect("target/niji");
    let dir = scratch::Scratch::dir("s27_1_g_0");
    let libc = libc_by_path(&niji, &dir);
    let lib_glob = dir.join("libglob.so");
    let lib_dep = dir.join("libord_dep.so");
    let lib_top = dir.join("libord_top.so");
    let libif = dir.join("libifunc.so");
    build_so(&lib_glob, "int shared_sym(void) { return 11; }\n", &[]);
    build_so(&lib_dep, r#"
extern void push_ev(int);
__attribute__((constructor)) static void c(void) { push_ev(1); }
int dep_mark(void) { return 1; }
"#, &[]);
    build_so(&lib_top, r#"
extern void push_ev(int);
extern int dep_mark(void);
__attribute__((constructor)) static void c(void) { push_ev(2); }
int shared_sym(void) { return 22; }
int from_top(void) { return dep_mark() * shared_sym(); }
"#, &[lib_dep.to_str().unwrap()]);
    build_so(&libif, r#"
static int target_impl(void) { return 77; }
static int (*resolve_ifunc(void))(void) { return target_impl; }
int my_ifunc(void) __attribute__((ifunc("resolve_ifunc")));
int call_ifunc(void) { return my_ifunc(); }
"#, &[]);
    let exe = dir.join("prog");
    build_exe(&niji, &libc, &exe, r#"
#define _GNU_SOURCE
#include <dlfcn.h>
static int ev[8], nev;
void push_ev(int v) { if (nev < 8) ev[nev++] = v; }
int main(int argc, char **argv) {
    if (argc < 4) return 1;
    void *hg = dlopen(argv[1], RTLD_NOW | RTLD_GLOBAL);
    void *ht = dlopen(argv[2], RTLD_NOW | RTLD_GLOBAL);
    if (!hg || !ht) return 2;
    /* Dependency order in one dlopen: dep ctor ran before top ctor. */
    if (nev != 2 || ev[0] != 1 || ev[1] != 2) return 3;
    /* Global scope order: earlier global lib_glob's shared_sym (11) beats lib_top's (22). */
    int (*f)(void) = (int (*)(void))dlsym(ht, "from_top");
    if (!f || f() != 11) return 4;
    void *hi = dlopen(argv[3], RTLD_NOW);
    if (!hi) return 5;
    int (*ci)(void) = (int (*)(void))dlsym(hi, "call_ifunc");
    if (!ci || ci() != 77) return 6;
    dlclose(hi);
    dlclose(ht);
    dlclose(hg);
    return 0;
}
"#, &["-Wl,--export-dynamic"]);
    let o = Command::new(&exe).args([&lib_glob, &lib_top, &libif]).output().unwrap();
    assert!(o.status.success(), "s27_1_g_0 failed {:?}: {}", o.status, String::from_utf8_lossy(&o.stderr));
}

/// §27.1 Failure: `NULL` plus `dlerror` text: file not found, wrong ELF class, undefined symbol (with `RTLD_NOW`), static TLS exhaustion, or a version mismatch.
///
/// `s27_dlopen_failures`: the failure corpus (a missing file, files that are not loadable
/// objects, the wrong ELF class, a missing dependency, an undefined symbol under RTLD_NOW, a
/// missing version, bad modes, RTLD_NOLOAD),
/// each a NULL handle with the reference's dlerror text. Static TLS exhaustion is checked by
/// `s27_dlopen_tls_surplus` (s27_3_c_0). Checked on the reference and on libniji's loader.
#[test]
fn s27_1_f_0() {
    let out = conformance(&["s27_dlopen_failures"]);
    // run.sh prints nothing for a program that passes: the summary proves it ran on both.
    assert!(out.lines().any(|l| l == "conformance: 1 passed, 0 failed"), "s27_dlopen_failures did not pass on both:\n{out}");
}

/// §27.2 Contract: Libraries named in `LD_AUDIT` (or `DT_AUDIT`) receive callbacks for library
/// search (`la_objsearch`), object load/unload (`la_objopen`/`la_objclose`), and symbol binding
/// (`la_symbind64`, including binding redirection).
#[test]
fn s27_2_c_0() {
    let niji = root().join("target/niji").canonicalize().expect("target/niji");
    let dir = scratch::Scratch::dir("s27_2_c_0");
    let libc = libc_by_path(&niji, &dir);
    let lib_target = dir.join("libaudtgt.so");
    let lib_plug = dir.join("libaudplug.so");
    let lib_audit = dir.join("libauditor.so");
    build_so(&lib_target, "int target_fn(void) { return 10; }\n", &[]);
    build_so(&lib_plug, "int plug_fn(void) { return 5; }\n", &[]);
    build_so(
        &lib_audit,
        r#"
static long sys_write(const char *s, unsigned long n) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(1L), "D"(1L), "S"(s), "d"(n) : "rcx", "r11", "memory");
    return r;
}
static unsigned long slen(const char *s) {
    unsigned long n = 0;
    while (s && s[n]) n++;
    return n;
}
static int seq(const char *a, const char *b) {
    if (!a || !b) return 0;
    while (*a && *b && *a == *b) { a++; b++; }
    return *a == *b;
}
static void emit(const char *s) { sys_write(s, slen(s)); }
static int redirect_fn(void) { return 77; }
typedef struct {
    unsigned int st_name;
    unsigned char st_info, st_other;
    unsigned short st_shndx;
    unsigned long st_value, st_size;
} Sym64;
unsigned int la_version(unsigned int v) { return v; }
char *la_objsearch(const char *name, unsigned long *cookie, unsigned int flag) {
    (void)cookie; (void)flag;
    emit("search:\n");
    return (char *)name;
}
unsigned int la_objopen(void *map, long lmid, unsigned long *cookie) {
    (void)map; (void)lmid;
    *cookie = 1;
    emit("open:\n");
    return 3U; /* LA_FLG_BINDTO | LA_FLG_BINDFROM */
}
unsigned long la_symbind64(Sym64 *sym, unsigned int ndx, unsigned long *rc,
                           unsigned long *dc, unsigned int *flags, const char *name) {
    (void)ndx; (void)rc; (void)dc;
    *flags |= 3U; /* LA_SYMB_NOPLTENTER | LA_SYMB_NOPLTEXIT */
    if (seq(name, "target_fn")) {
        emit("bind:target_fn\n");
        return (unsigned long)&redirect_fn;
    }
    return sym->st_value;
}
unsigned int la_objclose(unsigned long *cookie) {
    (void)cookie;
    emit("close:\n");
    return 0;
}
"#,
        &[],
    );
    let prog_src = r#"
#define _GNU_SOURCE
#include <dlfcn.h>
extern int target_fn(void);
int main(int argc, char **argv) {
    if (target_fn() != 77) return 1;
    if (argc > 1) {
        void *h = dlopen(argv[1], RTLD_NOW);
        if (!h) return 2;
        if (dlclose(h) != 0) return 3;
    }
    return 0;
}
"#;
    let rpath = format!("-Wl,-rpath,{}", dir.display());
    let exe = dir.join("prog_ld_audit");
    build_exe(&niji, &libc, &exe, prog_src, &[lib_target.to_str().unwrap(), &rpath]);
    let o = Command::new(&exe).arg(&lib_plug).env("LD_AUDIT", &lib_audit).output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success(), "LD_AUDIT failed {:?}: {}", o.status, String::from_utf8_lossy(&o.stderr));
    for want in ["search:", "open:", "bind:target_fn", "close:"] {
        assert!(out.contains(want), "LD_AUDIT missing `{want}` in:\n{out}");
    }

    let dt_audit = format!("-Wl,--audit={}", lib_audit.display());
    let exe_dt = dir.join("prog_dt_audit");
    build_exe(&niji, &libc, &exe_dt, prog_src, &[lib_target.to_str().unwrap(), &rpath, &dt_audit]);
    let o2 = Command::new(&exe_dt).arg(&lib_plug).env_remove("LD_AUDIT").output().unwrap();
    let out2 = String::from_utf8_lossy(&o2.stdout);
    assert!(o2.status.success(), "DT_AUDIT failed {:?}: {}", o2.status, String::from_utf8_lossy(&o2.stderr));
    for want in ["search:", "open:", "bind:target_fn", "close:"] {
        assert!(out2.contains(want), "DT_AUDIT missing `{want}` in:\n{out2}");
    }
}

/// §27.3 Contract: Return the address of a TLS variable, given a module ID and an offset, for the calling thread. The block is allocated on first access for modules loaded by `dlopen`.
///
/// `s27_dlopen_tls_surplus`: objects with `PT_TLS` opened by `dlopen` (global-dynamic,
/// local-dynamic, initial-exec and TLS-descriptor accesses), from the main thread, a thread
/// created before the `dlopen`, one created after it and 32 created while it runs: each sees the
/// initial image, zeros past it, the alignment and a block of its own. Also the static TLS
/// exhaustion text (s27_1_f_0) and 80 failed opens of an initial-exec object that each give their
/// static TLS place back. libniji places blocks of objects with `DF_STATIC_TLS` in the static
/// surplus at `dlopen` and makes the others per thread on first access
/// (`s27_dlopen_tls_dynamic`, s27_3_f_0).
/// Checked on the reference and on libniji's loader.
#[test]
fn s27_3_c_0() {
    let out = conformance(&["s27_dlopen_tls_surplus"]);
    assert!(out.lines().any(|l| l == "conformance: 1 passed, 0 failed"), "s27_dlopen_tls_surplus did not pass on both:\n{out}");
}

/// §27.3 Failure: None. Allocation failure aborts the process. ⚑ ARB: there is no error channel for a lazy allocation.
///
/// `s27_dlopen_tls_dynamic`: a 1 GiB global-dynamic block under a 512 MiB address-space limit
/// ends a forked child at its first access with status 127 and "cannot allocate memory for
/// thread-local data". The same program proves s27_3_c_0's "allocated on first access" for
/// objects without DF_STATIC_TLS (D-27.39): 64 copies of a 16 KiB object (global-dynamic
/// and TLS descriptors) open at once, each thread's block its own (image, then zeros); an
/// initial-exec object still finds static room after them; 200 open/touch/close cycles with a
/// thread ending before or after the dlclose do not grow the address space; and
/// `glibc.rtld.optional_static_tls` sets the static surplus to its value plus 1200 bytes (D-27.94).
/// Checked on the reference and on
/// libniji's loader.
#[test]
fn s27_3_f_0() {
    let out = conformance(&["s27_dlopen_tls_dynamic"]);
    assert!(out.lines().any(|l| l == "conformance: 1 passed, 0 failed"), "s27_dlopen_tls_dynamic did not pass on both:\n{out}");
}

/// §27.4 Contract: `_r_debug` and `_dl_debug_state` implement the debugger rendezvous. The debugger sets a breakpoint on `_dl_debug_state` and walks the `r_debug.r_map` list after each change. Since 2.35 `r_version` is 2, which adds a linked list of namespaces.
#[test]
fn s27_4_c_0() {
    let niji = root().join("target/niji").canonicalize().expect("target/niji");
    let dir = scratch::Scratch::dir("s27_4_c_0");
    let libc = libc_by_path(&niji, &dir);
    let lib = dir.join("librdv.so");
    build_so(&lib, "int rdv_val(void) { return 3; }\n", &[]);
    let exe = dir.join("prog");
    build_exe(&niji, &libc, &exe, r#"
#define _GNU_SOURCE
#include <dlfcn.h>
#include <elf.h>
#include <link.h>
#include <stddef.h>
#include <string.h>
extern ElfW(Dyn) _DYNAMIC[];
static int has_map(struct link_map *m, const char *path) {
    for (; m; m = m->l_next)
        if (m->l_name && strcmp(m->l_name, path) == 0) return 1;
    return 0;
}
int main(int argc, char **argv) {
    if (argc < 2) return 1;
    struct r_debug *rd = NULL;
    for (ElfW(Dyn) *d = _DYNAMIC; d->d_tag != DT_NULL; d++)
        if (d->d_tag == DT_DEBUG) rd = (struct r_debug *)d->d_un.d_ptr;
    void *ld = dlopen("ld-linux-x86-64.so.2", RTLD_NOW | RTLD_NOLOAD);
    if (!rd || !ld) return 2;
    if (rd != (struct r_debug *)dlsym(ld, "_r_debug")) return 3;
    if (rd->r_version != 2 || rd->r_state != RT_CONSISTENT) return 4;
    if ((void *)rd->r_brk != dlsym(ld, "_dl_debug_state") || !rd->r_ldbase) return 5;
    if (*(struct r_debug **)((char *)rd + 40) != NULL) return 6;
    if (has_map(rd->r_map, argv[1])) return 7;
    void *h = dlopen(argv[1], RTLD_NOW);
    if (!h || !has_map(rd->r_map, argv[1])) return 8;
    void *hns = dlmopen(LM_ID_NEWLM, argv[1], RTLD_NOW);
    if (!hns) return 9;
    struct r_debug *next_ns = *(struct r_debug **)((char *)rd + 40);
    if (!next_ns || next_ns->r_version != 2 || !has_map(next_ns->r_map, argv[1])) return 10;
    dlclose(hns);
    dlclose(h);
    if (has_map(rd->r_map, argv[1])) return 11;
    return 0;
}
"#, &[]);
    let o = Command::new(&exe).arg(&lib).output().unwrap();
    assert!(o.status.success(), "s27_4_c_0 failed {:?}: {}", o.status, String::from_utf8_lossy(&o.stderr));
}

/// §27.5 Contract: Report CPU features as detected by the dynamic linker (CPUID plus OS support via XCR0, masked by `glibc.cpu.hwcaps` tunables): "present" means the CPU supports the feature, and "active" means it is also usable.
#[test]
fn s27_5_c_0() {
    let out = conformance(&["s27_cpuid_feature_leaf"]);
    assert_not_pending(&out, "s27_cpuid_feature_leaf");
    let niji = root().join("target/niji").canonicalize().expect("target/niji");
    let dir = scratch::Scratch::dir("s27_5_c_0");
    let libc = libc_by_path(&niji, &dir);
    let exe = dir.join("prog");
    build_exe(&niji, &libc, &exe, r#"
#include <sys/platform/x86.h>
int main(void) {
    if (!CPU_FEATURE_PRESENT(SSE2) || !CPU_FEATURE_ACTIVE(SSE2)) return 1;
    if (CPU_FEATURE_ACTIVE(AVX) && !CPU_FEATURE_PRESENT(AVX)) return 2;
    if (CPU_FEATURE_ACTIVE(AVX2) && !CPU_FEATURE_PRESENT(AVX2)) return 3;
    if (CPU_FEATURE_ACTIVE(AVX512F) && !CPU_FEATURE_PRESENT(AVX512F)) return 4;
    if (__x86_get_cpuid_feature_leaf(0) == (void *)0) return 5;
    if (__x86_get_cpuid_feature_leaf(9999) == (void *)0) return 6;
    return 0;
}
"#, &[]);
    let o = Command::new(&exe).output().unwrap();
    assert!(o.status.success(), "s27_5_c_0 dynamic failed {:?}: {}", o.status, String::from_utf8_lossy(&o.stderr));
}
