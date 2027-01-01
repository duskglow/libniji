// Specified from spec §27 (phase 14).
// Specify a test by replacing its stub with a real #[test] fn of the SAME NAME (see crates/spectest).
// Once a file contains specified tests, `cargo xtask stubs` stops rewriting it and only checks coverage.

//! Translation-layer tests for the exported symbols of spec §27 (17 entries).
//! Test names keep the exported C name verbatim (`sym_<name>`) for traceability.
#![allow(non_snake_case, clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects, missing_docs)]

use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

#[path = "../../core/tests/support/scratch.rs"]
mod scratch;
mod products;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Build and run a small dynamic C program under libniji's `ld-linux-x86-64.so.2` and `libc.so.6`
/// (with optional `-shared` helper libraries passed on argv).
fn run_dynamic_probe(tag: &str, helpers: &[(&str, &str)], main_src: &str, extra_flags: &[&str]) {
    let niji = root().join("target/niji").canonicalize().expect("target/niji missing: run `cargo xtask so`");
    let ld = niji.join("ld-linux-x86-64.so.2");
    let libc = niji.join("libc.so.6");
    let crt1 = niji.join("niji-crt1.o");
    assert!(ld.exists() && libc.exists() && crt1.exists(), "products missing: run `cargo xtask so`");
    let dir = scratch::Scratch::dir(&format!("s27-sym-{tag}"));
    let mut built_helpers = Vec::new();
    for (name, src) in helpers {
        let c = dir.join(format!("{name}.c"));
        let so = dir.join(format!("{name}.so"));
        std::fs::write(&c, src).unwrap();
        let o = Command::new("cc")
            .args(["-std=gnu17", "-O1", "-fPIC", "-shared", "-nostdlib", "-fno-stack-protector", "-fcf-protection=none"])
            .arg(&c)
            .arg("-o")
            .arg(&so)
            .output()
            .unwrap();
        assert!(o.status.success(), "{tag} helper {name}: {}", String::from_utf8_lossy(&o.stderr));
        built_helpers.push(so);
    }
    let main_c = dir.join("main.c");
    let exe = dir.join("prog");
    std::fs::write(&main_c, main_src).unwrap();
    let o = Command::new("cc")
        .args(["-std=gnu17", "-O1", "-nostdlib", "-fno-builtin", "-fno-stack-protector", "-fcf-protection=none"])
        .arg(format!("-Wl,--dynamic-linker={}", ld.display()))
        .arg(&crt1)
        .arg(&main_c)
        .arg(&libc)
        .args(extra_flags)
        .arg("-lgcc")
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(o.status.success(), "{tag} link failed: {}", String::from_utf8_lossy(&o.stderr));
    let o = Command::new(&exe)
        .args(&built_helpers)
        .env("LD_LIBRARY_PATH", &niji)
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "{tag} exited {:?}: stdout={} stderr={}",
        o.status,
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr),
    );
}

/// Static + dynamic verification of `_dl_mcount_wrapper`, `_dl_mcount_wrapper_check`, and
/// `_dl_mcount` (cached once per test binary).
fn mcount_symbols_probe() {
    static OK: OnceLock<()> = OnceLock::new();
    OK.get_or_init(|| {
        let niji = root().join("target/niji").canonicalize().expect("target/niji");
        let ld = niji.join("ld-linux-x86-64.so.2");
        let dir = scratch::Scratch::dir("s27-sym-mcount");
        let stat_c = dir.join("stat.c");
        let stat_exe = dir.join("stat");
        std::fs::write(&stat_c, r#"
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
extern void _dl_mcount_wrapper(void *selfpc);
extern void monstartup(unsigned long lowpc, unsigned long highpc);
extern void _mcleanup(void);
static int __attribute__((noinline)) target_a(void) { return 11; }
static int __attribute__((noinline)) target_b(void) { return 22; }
static uint64_t rd64(const unsigned char *p) {
    uint64_t v = 0;
    memcpy(&v, p, sizeof v);
    return v;
}
int main(void) {
    errno = 17;
    _dl_mcount_wrapper(NULL);
    _dl_mcount_wrapper_check(NULL);
    _dl_mcount_wrapper((void *)target_a);
    _dl_mcount_wrapper_check((void *)target_b);
    if (errno != 17) return 1;
    uintptr_t addrs[3] = { (uintptr_t)target_a, (uintptr_t)target_b, (uintptr_t)main };
    uintptr_t lo = addrs[0], hi = addrs[0];
    for (int i = 1; i < 3; i++) {
        if (addrs[i] < lo) lo = addrs[i];
        if (addrs[i] > hi) hi = addrs[i];
    }
    if (lo > 0x400) lo -= 0x400;
    hi += 0x1000;
    monstartup((unsigned long)lo, (unsigned long)hi);
    _dl_mcount_wrapper((void *)target_a);
    _dl_mcount_wrapper_check((void *)target_b);
    _dl_mcount_wrapper(NULL);
    _dl_mcount_wrapper_check(NULL);
    _mcleanup();
    FILE *f = fopen("gmon.out", "rb");
    if (!f) return 2;
    if (fseek(f, 0, SEEK_END) != 0) { fclose(f); return 3; }
    long sz = ftell(f);
    if (sz < 61) { fclose(f); return 4; }
    rewind(f);
    unsigned char *buf = (unsigned char *)malloc((size_t)sz);
    if (!buf) { fclose(f); return 5; }
    size_t n = fread(buf, 1, (size_t)sz, f);
    fclose(f);
    if (n != (size_t)sz || memcmp(buf, "gmon\x01\0\0\0", 8) != 0 || buf[20] != 0) { free(buf); return 6; }
    uint32_t bins = 0;
    memcpy(&bins, buf + 37, sizeof bins);
    size_t off = 20 + 41 + (size_t)bins * 2;
    int saw_a = 0, saw_b = 0;
    while (off + 21 <= n && buf[off] == 1) {
        uint64_t from = rd64(buf + off + 1);
        uint64_t to = rd64(buf + off + 9);
        if (from >= (uint64_t)(uintptr_t)main && from < (uint64_t)(uintptr_t)main + 0x1000) {
            if (to == (uint64_t)(uintptr_t)target_a) saw_a++;
            if (to == (uint64_t)(uintptr_t)target_b) saw_b++;
        }
        off += 21;
    }
    free(buf);
    if (saw_a != 1 || saw_b != 1) return 7;
    return target_a() + target_b() == 33 ? 0 : 8;
}
"#).unwrap();
        let o = Command::new("cc")
            .args(["-std=gnu17", "-O1", "-static", "-nostdlib", "-fno-builtin"])
            .arg(niji.join("niji-crt1.o"))
            .arg(&stat_c)
            .arg(niji.join("libc.a"))
            .arg("-lgcc")
            .arg("-o")
            .arg(&stat_exe)
            .output()
            .unwrap();
        assert!(o.status.success(), "static mcount compile: {}", String::from_utf8_lossy(&o.stderr));
        let o = Command::new(&stat_exe).env_remove("GMON_OUT_PREFIX").current_dir(&dir).output().unwrap();
        assert!(o.status.success(), "static mcount run {:?}: {}", o.status, String::from_utf8_lossy(&o.stderr));

        let dyn_src = r#"
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stddef.h>
#include <stdint.h>
extern void _dl_mcount(uintptr_t frompc, uintptr_t selfpc);
extern void _dl_mcount_wrapper(void *selfpc);
static int __attribute__((noinline)) fn(void) { return 7; }
int main(void) {
    errno = 29;
    _dl_mcount((uintptr_t)main, (uintptr_t)fn);
    _dl_mcount(0, 0);
    void *ld = dlopen("ld-linux-x86-64.so.2", RTLD_NOW | RTLD_NOLOAD);
    if (!ld) return 1;
    void (*mc)(uintptr_t, uintptr_t) = (void (*)(uintptr_t, uintptr_t))dlsym(ld, "_dl_mcount");
    if (!mc || mc != _dl_mcount) return 2;
    mc((uintptr_t)main, (uintptr_t)fn);
    _dl_mcount_wrapper((void *)fn);
    _dl_mcount_wrapper_check((void *)fn);
    _dl_mcount_wrapper(NULL);
    _dl_mcount_wrapper_check(NULL);
    if (errno != 29) return 3;
    return fn() == 7 ? 0 : 4;
}
"#;
        run_dynamic_probe("mcount-dyn", &[], dyn_src, &[ld.to_str().unwrap()]);
    });
}

/// §27.1 / D-27.5: a static program's segment and the vDSO are found, with their
/// `PT_GNU_EH_FRAME`; the stack, `_end` and 0 are not (conformance program); the unwinder that
/// a C++ throw uses finds frames through it (s22_once_unwind, s22_once_cxx).
#[test]
fn sym__dl_find_object() {
    products::exported("_dl_find_object");
    products::conformance(&["s27_dl_find_object", "s22_once_unwind"]);
}

/// §27.1: Static program: the main program and the vDSO, the fields, early stop (conformance program).
#[test]
fn sym_dl_iterate_phdr() {
    products::exported("dl_iterate_phdr");
    products::conformance(&["s27_dl_iterate_phdr"]);
}

/// no spec clause: `stime` is compat-only (CONF-SYMS-2): `libc.so.6` has `stime@GLIBC_2.2.5` as a non-default
/// version, and no program linked anew finds it.
#[test]
fn stime_is_compat_only() {
    // no spec clause: a product check of the compat-only version (D-27.4)
    products::compat_versioned("stime", "GLIBC_2.2.5");
}

/// no spec clause: `__default_morecore` and `tr_break` are compat-only (LG-11, D-3.5): `libc.so.6`
/// has them at `@GLIBC_2.2.5` as non-default versions, `libc.a` has neither, and no program
/// linked anew finds them.
#[test]
fn malloc_compat_names_are_compat_only() {
    // no spec clause: a product check of the compat-only versions (LG-11)
    products::compat_versioned("__default_morecore", "GLIBC_2.2.5");
    products::compat_versioned("tr_break", "GLIBC_2.2.5");
}

/// §27.1: `_dl_mcount_wrapper_check` exported by `libc.so.6` at `GLIBC_2.2.5` and defined in
/// `libc.a`; safe no-op when profiling is off (or NULL) and records arcs when `monstartup` is on.
#[test]
fn sym__dl_mcount_wrapper_check() {
    products::exported("_dl_mcount_wrapper_check");
    products::archived("_dl_mcount_wrapper_check");
    niji_boundary::posix::s27_dynlink::_dl_mcount_wrapper_check(core::ptr::null_mut());
    mcount_symbols_probe();
}

/// §27.1: `_dl_mcount_wrapper` exported by `libc.so.6` at `GLIBC_2.2.5` and defined in `libc.a`;
/// safe no-op when profiling is off (or NULL) and records arcs when `monstartup` is on.
#[test]
fn sym__dl_mcount_wrapper() {
    products::exported("_dl_mcount_wrapper");
    products::archived("_dl_mcount_wrapper");
    niji_boundary::posix::s27_dynlink::_dl_mcount_wrapper(core::ptr::null_mut());
    mcount_symbols_probe();
}

/// §27.2: `_dl_mcount` exported by `ld-linux-x86-64.so.2` at `GLIBC_2.2.5`; callable directly and
/// via `dlsym` without error when `LD_PROFILE` is inactive.
#[test]
fn sym__dl_mcount() {
    products::ld_exported("_dl_mcount");
    mcount_symbols_probe();
}

/// §27.1: `dladdr` exported by `libc.so.6` at its default version and defined in `libc.a`; maps
/// addresses to loaded objects and nearest dynamic symbols.
#[test]
fn sym_dladdr() {
    products::exported("dladdr");
    products::archived("dladdr");
    products::conformance(&["s27_dladdr"]);
}

/// §27.1: `dladdr1` exported by `libc.so.6` at its default version and defined in `libc.a`; returns
/// `RTLD_DL_SYMENT` and `RTLD_DL_LINKMAP` extra info.
#[test]
fn sym_dladdr1() {
    products::exported("dladdr1");
    products::archived("dladdr1");
    products::conformance(&["s27_dladdr"]);
}

/// §27.1: `dlclose` exported by `libc.so.6` at its default version and defined in `libc.a`; static
/// fallback returns -1 with `dlerror`, dynamic unloads reference-counted handles.
#[test]
fn sym_dlclose() {
    products::exported("dlclose");
    products::archived("dlclose");
    assert_eq!(niji_boundary::posix::s27_dynlink::dlclose(core::ptr::null_mut()), -1);
    assert!(!niji_boundary::posix::s27_dynlink::dlerror().is_null());
    assert!(niji_boundary::posix::s27_dynlink::dlerror().is_null());
    products::conformance(&["s27_dlopen_failures", "s27_dlopen_tls_dynamic"]);
}

/// §27.1: `dlerror` exported by `libc.so.6` at its default version and defined in `libc.a`; returns
/// per-thread pending error text once and clears it.
#[test]
fn sym_dlerror() {
    products::exported("dlerror");
    products::archived("dlerror");
    products::conformance(&["s27_dlerror_threads"]);
}

/// §27.1: `dlinfo` exported by `libc.so.6` at its default version and defined in `libc.a`; answers
/// `RTLD_DI_*` requests on open handles.
#[test]
fn sym_dlinfo() {
    products::exported("dlinfo");
    products::archived("dlinfo");
    products::conformance(&["s27_dlinfo"]);
}

/// §27.1: `dlmopen` exported by `libc.so.6` at its default version and defined in `libc.a`; loads
/// an isolated library copy into `LM_ID_NEWLM` under libniji's loader.
#[test]
fn sym_dlmopen() {
    products::exported("dlmopen");
    products::archived("dlmopen");
    assert!(niji_boundary::posix::s27_dynlink::dlmopen(0, core::ptr::null(), 2).is_null());
    assert!(!niji_boundary::posix::s27_dynlink::dlerror().is_null());
    run_dynamic_probe(
        "dlmopen",
        &[("libns", "static int counter = 0; int bump(void) { return ++counter; }\n")],
        r#"
#define _GNU_SOURCE
#include <dlfcn.h>
int main(int argc, char **argv) {
    if (argc < 2) return 1;
    void *h0 = dlopen(argv[1], RTLD_NOW);
    void *h1 = dlmopen(LM_ID_NEWLM, argv[1], RTLD_NOW);
    if (!h0 || !h1 || h0 == h1) return 2;
    Lmid_t id0 = -1, id1 = -1;
    if (dlinfo(h0, RTLD_DI_LMID, &id0) != 0 || id0 != LM_ID_BASE) return 3;
    if (dlinfo(h1, RTLD_DI_LMID, &id1) != 0 || id1 == LM_ID_BASE) return 4;
    int (*b0)(void) = (int (*)(void))dlsym(h0, "bump");
    int (*b1)(void) = (int (*)(void))dlsym(h1, "bump");
    if (!b0 || !b1 || b0 == b1) return 5;
    if (b0() != 1 || b0() != 2 || b1() != 1) return 6;
    if (dlclose(h1) != 0 || dlclose(h0) != 0) return 7;
    return 0;
}
"#,
        &[],
    );
}

/// §27.1: `dlopen` exported by `libc.so.6` at its default version and defined in `libc.a`.
#[test]
fn sym_dlopen() {
    products::exported("dlopen");
    products::archived("dlopen");
    products::conformance(&["s27_dlopen_failures", "s27_dlsym_handles"]);
}

/// §27.1: `dlsym` exported by `libc.so.6` at its default version and defined in `libc.a`.
#[test]
fn sym_dlsym() {
    products::exported("dlsym");
    products::archived("dlsym");
    products::conformance(&["s27_dlsym_handles", "s27_dynlink_helper_dlsym"]);
}

/// §27.1: `dlvsym` exported by `libc.so.6` at its default version and defined in `libc.a`.
#[test]
fn sym_dlvsym() {
    products::exported("dlvsym");
    products::archived("dlvsym");
    products::conformance(&["s27_dlsym_handles"]);
}

/// §27.4: `_r_debug` exported by `ld-linux-x86-64.so.2` at `GLIBC_2.2.5`; version 2 rendezvous
/// reachable via `DT_DEBUG` and `dlsym` with `RT_CONSISTENT` and valid `r_map`/`r_brk`/`r_ldbase`.
#[test]
fn sym__r_debug() {
    products::ld_exported("_r_debug");
    run_dynamic_probe(
        "r_debug",
        &[],
        r#"
#define _GNU_SOURCE
#include <dlfcn.h>
#include <elf.h>
#include <link.h>
#include <stddef.h>
extern ElfW(Dyn) _DYNAMIC[];
int main(void) {
    struct r_debug *dt = NULL;
    for (ElfW(Dyn) *d = _DYNAMIC; d->d_tag != DT_NULL; d++) {
        if (d->d_tag == DT_DEBUG) dt = (struct r_debug *)d->d_un.d_ptr;
    }
    void *ld = dlopen("ld-linux-x86-64.so.2", RTLD_NOW | RTLD_NOLOAD);
    if (!ld || !dt) return 1;
    struct r_debug *own = (struct r_debug *)dlsym(ld, "_r_debug");
    void *brk = dlsym(ld, "_dl_debug_state");
    if (!own || own != dt || !brk) return 2;
    if (own->r_version != 2 || own->r_state != RT_CONSISTENT) return 3;
    if ((void *)own->r_brk != brk || !own->r_map || !own->r_ldbase) return 4;
    return 0;
}
"#,
        &[],
    );
}

/// §27.3: `__tls_get_addr` exported by `ld-linux-x86-64.so.2` at `GLIBC_2.3`; resolves dynamic
/// TLS blocks on first access across threads.
#[test]
fn sym___tls_get_addr() {
    products::ld_exported("__tls_get_addr");
    products::conformance(&["s27_dlopen_tls_dynamic", "s27_dlopen_tls_surplus"]);
}

/// §27.5 / D-27.6: `libc.so.6` exports it at `GLIBC_2.33`; a static C program using the
/// installed `<sys/platform/x86.h>` macros sees the raw CPUID words of each leaf, active bits
/// only where present (and AVX/AVX-512 only with OS state), and the shared all-zero entry for
/// an index past the table (conformance program).
#[test]
fn sym___x86_get_cpuid_feature_leaf() {
    products::exported("__x86_get_cpuid_feature_leaf");
    // The node glibc 2.39 exports it at (spec/symbols.tsv 2.33), pinned apart from versions.tsv.
    products::exported_at("__x86_get_cpuid_feature_leaf", "GLIBC_2.33");
    products::conformance(&["s27_cpuid_feature_leaf"]);
}
