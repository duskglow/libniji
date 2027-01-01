//! End-to-end tests for `LD_AUDIT`, `DT_AUDIT`, `DT_DEPAUDIT`, and `ld.so --audit`
//! (`rtld-audit(7)`, spec §27.2 / `s27_2_c_0`):
//! - `la_version` handshake, skip-on-0, missing/invalid auditor diagnostics, multi-auditor order,
//!   `--audit`, `DT_AUDIT`, `DT_DEPAUDIT`, and libc-linked auditor (`SharedLibc` reuse)
//! - Lifecycle ordering (`la_activity`, `la_objopen`, `la_preinit`, `la_objclose`) across startup,
//!   `dlopen`, `dlclose`, and process teardown
//! - `la_objsearch` redirection (startup `DT_NEEDED` and `dlopen`) and `NULL` skip
//! - `la_symbind64` address redirection across eager (`-z now`), lazy PLT (`-z lazy`), and `dlsym`
//!   (`LA_SYMB_DLSYM`), chained auditors (`LA_SYMB_ALTVALUE`), and `LA_FLG_BINDFROM`/`LA_FLG_BINDTO`
//! - Isolated audit link-map namespaces
//! - `AT_SECURE` filtering (slash names skipped silently, untrusted bare names skipped silently,
//!   `LD_AUDIT` removed from child environment, `DT_AUDIT` with `/` skipped silently)
//!
//! Skips cleanly before `cargo xtask so` or without `cc`.

// ARCH(x86_64): the test programs and audit modules use x86-64 assembly and syscall numbers.
#![cfg(target_arch = "x86_64")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    missing_docs
)]

#[path = "../../core/tests/support/scratch.rs"]
mod scratch;
use scratch::Scratch;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use niji_ld::arch::{Arch, Native};

/// Minimal syscall helpers and `<link.h>` ABI definitions for `-nostdlib` audit modules and
/// test objects (raw `write(1, ...)` avoids stdio buffering races during process teardown).
const AUDIT_RT: &str = r#"
static long sys3(long n, long a, long b, long c) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c) : "rcx", "r11", "memory");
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
static int ends_with(const char *s, const char *suf) {
    unsigned long ls = slen(s), lf = slen(suf);
    if (lf > ls) return 0;
    return seq(s + (ls - lf), suf);
}
static void put_raw(const char *s) {
    if (s) sys3(1, 1, (long)s, (long)slen(s));
}
static void put_line(const char *s) {
    put_raw(s);
    sys3(1, 1, (long)"\n", 1);
}
static void put_kv(const char *k, const char *v) {
    put_raw(k);
    put_raw(v);
    sys3(1, 1, (long)"\n", 1);
}
static void put_u64(const char *k, unsigned long v) {
    char buf[32];
    int i = 31;
    buf[i] = 0;
    if (v == 0) {
        buf[--i] = '0';
    } else {
        while (v > 0 && i > 0) {
            buf[--i] = (char)('0' + (v % 10));
            v /= 10;
        }
    }
    put_kv(k, buf + i);
}

#define LAV_CURRENT 2U
#define LA_ACT_CONSISTENT 0U
#define LA_ACT_ADD 1U
#define LA_ACT_DELETE 2U
#define LA_FLG_BINDTO 1U
#define LA_FLG_BINDFROM 2U
#define LA_SER_ORIG 1U
#define LA_SER_LIBPATH 2U
#define LA_SER_RUNPATH 4U
#define LA_SER_CONFIG 8U
#define LA_SER_DEFAULT 64U
#define LA_SER_SECURE 128U
#define LA_SYMB_NOPLTENTER 1U
#define LA_SYMB_NOPLTEXIT 2U
#define LA_SYMB_STRUCTCALL 4U
#define LA_SYMB_DLSYM 8U
#define LA_SYMB_ALTVALUE 16U

struct link_map_t {
    unsigned long l_addr;
    const char *l_name;
    void *l_ld;
    struct link_map_t *l_next;
    struct link_map_t *l_prev;
};

typedef struct {
    unsigned int st_name;
    unsigned char st_info;
    unsigned char st_other;
    unsigned short st_shndx;
    unsigned long st_value;
    unsigned long st_size;
} Elf64_Sym_t;
"#;

fn target() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

struct Toolchain {
    niji: PathBuf,
    ld: PathBuf,
    libc: PathBuf,
    crt1: PathBuf,
}

fn toolchain(need_libc: bool) -> Option<Toolchain> {
    let niji_raw = target().join("niji");
    let ld_raw = niji_raw.join(Native::INTERP);
    if !ld_raw.exists() {
        eprintln!("SKIP: {} not built (run cargo xtask so)", ld_raw.display());
        return None;
    }
    if !Command::new("cc").arg("--version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("SKIP: no cc");
        return None;
    }
    let niji = std::fs::canonicalize(&niji_raw).unwrap();
    let ld = niji.join(Native::INTERP);
    let libc = niji.join("libc.so.6");
    let crt1 = niji.join("niji-crt1.o");
    if need_libc && (!libc.exists() || !crt1.exists()) {
        eprintln!("SKIP: libc.so.6 or niji-crt1.o not built (run cargo xtask so)");
        return None;
    }
    Some(Toolchain { niji, ld, libc, crt1 })
}

fn cc_nostdlib(d: &Path, out: &str, src: &str, flags: &[&str]) -> PathBuf {
    let c = d.join(format!("{}.c", out.replace('/', "_")));
    std::fs::write(&c, src).unwrap();
    let out_p = d.join(out);
    if let Some(p) = out_p.parent() {
        std::fs::create_dir_all(p).unwrap();
    }
    let o = Command::new("cc")
        .args(["-O1", "-fno-builtin", "-fno-stack-protector", "-fcf-protection=none", "-nostdlib"])
        .args(flags)
        .arg(&c)
        .arg("-o")
        .arg(&out_p)
        .output()
        .unwrap();
    assert!(o.status.success(), "cc {out}: {}", String::from_utf8_lossy(&o.stderr));
    out_p
}

fn cc_libc_prog(tc: &Toolchain, d: &Path, out: &str, src: &str, extra: &[&str]) -> PathBuf {
    let c = d.join(format!("{}.c", out.replace('/', "_")));
    std::fs::write(&c, src).unwrap();
    let out_p = d.join(out);
    let interp = format!("-Wl,--dynamic-linker={}", tc.ld.display());
    let o = Command::new("cc")
        .args(["-O1", "-fno-stack-protector", "-fcf-protection=none", "-nostdlib", "-fPIE", "-pie", &interp])
        .arg(&c)
        .arg(&tc.crt1)
        .args(extra)
        .arg(&tc.libc)
        .arg(&tc.ld)
        .args(["-lgcc", "-o"])
        .arg(&out_p)
        .output()
        .unwrap();
    assert!(o.status.success(), "cc_libc_prog {out}: {}", String::from_utf8_lossy(&o.stderr));
    out_p
}

fn run_in(d: &Path, bin: &Path, env: &[(&str, &str)], args: &[&str]) -> Output {
    let mut c = Command::new("timeout");
    c.args(["20", "env"])
        .args(env.iter().map(|(k, v)| format!("{k}={v}")))
        .arg(bin)
        .args(args)
        .current_dir(d)
        .env_clear();
    if let Some(p) = std::env::var_os("PATH") {
        c.env("PATH", p);
    }
    c.output().unwrap()
}

fn stdout_str(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr_str(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// s27_2_c_0: `LD_AUDIT` (colon-separated multi-auditor order), `ld.so --audit`, `DT_AUDIT`,
/// `DT_DEPAUDIT`, `la_version` handshake (receiving `LAV_CURRENT == 2`, silent skip on `0`,
/// diagnostics on missing file / missing `la_version` / unsupported version), and an audit module
/// linked against libniji's `libc.so.6` sharing early-initialized libc with the program.
#[test]
fn ld_audit_version_handshake_and_sources() {
    let Some(tc) = toolchain(true) else { return };
    let s = Scratch::dir_in(&target(), "ld-audit-handshake");
    let d = s.to_path_buf();
    let interp = format!("-Wl,--dynamic-linker={}", tc.ld.display());

    // Minimal `-nostdlib` program that prints `prog:ok` and exits 0.
    let prog_src = format!(
        r#"{AUDIT_RT}
void start_c(void) {{
    put_line("prog:ok");
    sys3(231, 0, 0, 0);
}}
__asm__(".globl _start\n_start:\n\tand $-16, %rsp\n\tcall start_c\n\thlt\n");
"#
    );
    let prog = cc_nostdlib(&d, "prog", &prog_src, &["-fPIE", "-pie", &interp]);

    // Auditor 1 & 2: print version received and return `v`.
    for (fname, tag) in [("libaud1.so", "a1"), ("libaud2.so", "a2")] {
        let src = format!(
            r#"{AUDIT_RT}
unsigned int la_version(unsigned int v) {{
    put_u64("{tag}:ver=", v);
    return v;
}}
void la_preinit(unsigned long *cookie) {{
    (void)cookie;
    put_line("{tag}:preinit");
}}
"#
        );
        cc_nostdlib(&d, fname, &src, &["-fPIC", "-shared"]);
    }

    // Auditor returning 0: must be silently skipped with no further callbacks and no stderr.
    let aud_zero_src = format!(
        r#"{AUDIT_RT}
unsigned int la_version(unsigned int v) {{
    put_u64("azero:ver=", v);
    return 0;
}}
void la_preinit(unsigned long *cookie) {{
    (void)cookie;
    put_line("azero:SHOULD_NOT_RUN");
}}
"#
    );
    cc_nostdlib(&d, "libaud_zero.so", &aud_zero_src, &["-fPIC", "-shared"]);

    // Auditor missing `la_version`.
    cc_nostdlib(&d, "libaud_nover.so", "int not_an_auditor(void) { return 1; }\n", &["-fPIC", "-shared"]);

    // Auditor returning unsupported version 99.
    let aud_badver_src = format!(
        r#"{AUDIT_RT}
unsigned int la_version(unsigned int v) {{
    (void)v;
    return 99;
}}
"#
    );
    cc_nostdlib(&d, "libaud_badver.so", &aud_badver_src, &["-fPIC", "-shared"]);

    // 1. Colon-separated `LD_AUDIT` with `aud1`, `aud_zero` (skipped silently), `aud2`.
    let o = run_in(&d, &prog, &[("LD_AUDIT", ":./libaud1.so::./libaud_zero.so:./libaud2.so:")], &[]);
    assert_eq!(o.status.code(), Some(0), "LD_AUDIT multi: {o:?}");
    assert!(o.stderr.is_empty(), "skip-on-0 must not write stderr: {o:?}");
    let out = stdout_str(&o);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines,
        ["a1:ver=2", "azero:ver=2", "a2:ver=2", "a1:preinit", "a2:preinit", "prog:ok"],
        "unexpected multi-auditor order: {out}"
    );

    // 2. `ld.so --audit` option.
    let o = run_in(&d, &tc.ld, &[], &["--audit", "./libaud1.so:./libaud2.so", "./prog"]);
    assert_eq!(o.status.code(), Some(0), "--audit: {o:?}");
    assert!(o.stderr.is_empty(), "--audit stderr: {o:?}");
    assert_eq!(
        stdout_str(&o).lines().collect::<Vec<_>>(),
        ["a1:ver=2", "a2:ver=2", "a1:preinit", "a2:preinit", "prog:ok"]
    );

    // 3. `DT_AUDIT` (`-Wl,--audit=...`) and `DT_DEPAUDIT` (`-Wl,--depaudit=...`).
    let prog_dt_audit = cc_nostdlib(
        &d,
        "prog_dt_audit",
        &prog_src,
        &["-fPIE", "-pie", &interp, "-Wl,--audit=./libaud1.so:./libaud2.so"],
    );
    let o = run_in(&d, &prog_dt_audit, &[], &[]);
    assert_eq!(o.status.code(), Some(0), "DT_AUDIT: {o:?}");
    assert!(o.stderr.is_empty(), "DT_AUDIT stderr: {o:?}");
    assert_eq!(
        stdout_str(&o).lines().collect::<Vec<_>>(),
        ["a1:ver=2", "a2:ver=2", "a1:preinit", "a2:preinit", "prog:ok"]
    );

    let prog_dt_depaudit = cc_nostdlib(
        &d,
        "prog_dt_depaudit",
        &prog_src,
        &["-fPIE", "-pie", &interp, "-Wl,--depaudit=./libaud2.so"],
    );
    let o = run_in(&d, &prog_dt_depaudit, &[], &[]);
    assert_eq!(o.status.code(), Some(0), "DT_DEPAUDIT: {o:?}");
    assert!(o.stderr.is_empty(), "DT_DEPAUDIT stderr: {o:?}");
    assert_eq!(
        stdout_str(&o).lines().collect::<Vec<_>>(),
        ["a2:ver=2", "a2:preinit", "prog:ok"]
    );

    // 4. Error diagnostics: missing file, missing `la_version`, unsupported version; program still runs.
    for (aud, want_err) in [
        ("./missing_aud.so", "cannot open shared object file; ignored."),
        ("./libaud_nover.so", "undefined symbol: la_version; ignored."),
        ("./libaud_badver.so", "unsupported audit interface version; ignored."),
    ] {
        let o = run_in(&d, &prog, &[("LD_AUDIT", aud)], &[]);
        assert_eq!(o.status.code(), Some(0), "{aud} must not abort startup: {o:?}");
        assert_eq!(stdout_str(&o), "prog:ok\n", "{aud} stdout: {o:?}");
        let err = stderr_str(&o);
        assert!(
            err.contains(&format!("ERROR: ld.so: object '{aud}' cannot be loaded as audit interface: {want_err}")),
            "{aud} stderr: {err}"
        );
    }

    // 5. Audit module linked against libniji's `libc.so.6` running with a libc-linked program.
    let aud_libc_c = d.join("libaud_libc.c");
    std::fs::write(
        &aud_libc_c,
        r#"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
unsigned int la_version(unsigned int v) {
    char *buf = (char *)malloc(64);
    if (buf) {
        int n = snprintf(buf, 64, "aud_libc:ver=%u\n", v);
        if (n > 0) (void)write(1, buf, (size_t)n);
        free(buf);
    }
    return v;
}
"#,
    )
    .unwrap();
    let o = Command::new("cc")
        .args(["-O1", "-fno-stack-protector", "-fcf-protection=none", "-nostdlib", "-fPIC", "-shared"])
        .arg(&aud_libc_c)
        .arg(&tc.libc)
        .args(["-lgcc", "-o"])
        .arg(d.join("libaud_libc.so"))
        .output()
        .unwrap();
    assert!(o.status.success(), "cc libaud_libc.so: {}", String::from_utf8_lossy(&o.stderr));

    let cprog = cc_libc_prog(
        &tc,
        &d,
        "cprog",
        r#"
#include <stdio.h>
#include <stdlib.h>
int main(void) {
    char *p = (char *)malloc(32);
    if (!p) return 2;
    snprintf(p, 32, "cprog:ok");
    puts(p);
    free(p);
    return 0;
}
"#,
        &[],
    );
    let lp = format!("{}:{}", d.display(), tc.niji.display());
    let o = run_in(&d, &cprog, &[("LD_LIBRARY_PATH", &lp), ("LD_AUDIT", "./libaud_libc.so")], &[]);
    assert_eq!(o.status.code(), Some(0), "libc auditor: {o:?}");
    assert!(o.stderr.is_empty(), "libc auditor stderr: {o:?}");
    assert_eq!(stdout_str(&o), "aud_libc:ver=2\ncprog:ok\n");
}

/// s27_2_c_0: full rtld-audit lifecycle ordering across startup, `dlopen`, `dlclose`, and process
/// teardown (`la_version`, `la_objopen` with `LM_ID_BASE` and per-auditor cookies, `la_activity`
/// `LA_ACT_ADD`/`LA_ACT_CONSISTENT`/`LA_ACT_DELETE`, `la_preinit` before constructors, and
/// `la_objclose` after destructors).
#[test]
fn ld_audit_lifecycle_activity_objopen_preinit_objclose() {
    let Some(tc) = toolchain(true) else { return };
    let s = Scratch::dir_in(&target(), "ld-audit-lifecycle");
    let d = s.to_path_buf();

    // Dependency library with constructor & destructor.
    let dep_src = format!(
        r#"{AUDIT_RT}
__attribute__((constructor)) static void dep_ctor(void) {{ put_line("ctor:dep"); }}
__attribute__((destructor)) static void dep_dtor(void) {{ put_line("dtor:dep"); }}
int dep_fn(void) {{ return 7; }}
"#
    );
    cc_nostdlib(&d, "libdep.so", &dep_src, &["-fPIC", "-shared", "-Wl,-soname,libdep.so"]);

    // Plugin loaded via `dlopen` and closed via `dlclose`.
    let plug_src = format!(
        r#"{AUDIT_RT}
__attribute__((constructor)) static void plug_ctor(void) {{ put_line("ctor:plug"); }}
__attribute__((destructor)) static void plug_dtor(void) {{ put_line("dtor:plug"); }}
int plug_fn(void) {{ return 13; }}
"#
    );
    cc_nostdlib(&d, "libplug.so", &plug_src, &["-fPIC", "-shared", "-Wl,-soname,libplug.so"]);

    // Lifecycle auditor assigning sequential cookies and tracing every callback.
    let aud_src = format!(
        r#"{AUDIT_RT}
static unsigned long next_cookie = 100;
static unsigned long plug_cookie = 0;

unsigned int la_version(unsigned int v) {{
    put_u64("la_version:", v);
    return v;
}}

void la_activity(unsigned long *cookie, unsigned int flag) {{
    (void)cookie;
    if (flag == LA_ACT_ADD) put_line("la_activity:ADD");
    else if (flag == LA_ACT_CONSISTENT) put_line("la_activity:CONSISTENT");
    else if (flag == LA_ACT_DELETE) put_line("la_activity:DELETE");
    else put_u64("la_activity:OTHER:", flag);
}}

unsigned int la_objopen(struct link_map_t *map, long lmid, unsigned long *cookie) {{
    unsigned long id = next_cookie++;
    *cookie = id;
    if (lmid != 0) put_line("err:bad_lmid");
    const char *nm = map && map->l_name ? map->l_name : "";
    if (nm[0] == 0) {{
        put_line("la_objopen:prog");
    }} else if (ends_with(nm, "libdep.so")) {{
        put_line("la_objopen:dep");
    }} else if (ends_with(nm, "libc.so.6")) {{
        put_line("la_objopen:libc");
    }} else if (ends_with(nm, "libplug.so")) {{
        plug_cookie = id;
        put_line("la_objopen:plug");
    }}
    return LA_FLG_BINDTO | LA_FLG_BINDFROM;
}}

void la_preinit(unsigned long *cookie) {{
    if (*cookie != 100) put_line("err:preinit_cookie");
    put_line("la_preinit");
}}

unsigned int la_objclose(unsigned long *cookie) {{
    if (*cookie == 100) {{
        put_line("la_objclose:prog");
    }} else if (*cookie == plug_cookie && plug_cookie != 0) {{
        put_line("la_objclose:plug");
    }} else {{
        put_line("la_objclose:other");
    }}
    return 0;
}}
"#
    );
    cc_nostdlib(&d, "libaud_life.so", &aud_src, &["-fPIC", "-shared"]);

    let prog_src = r#"
#include <dlfcn.h>
#include <unistd.h>
extern int dep_fn(void);
static void say(const char *s) {
    unsigned long n = 0;
    while (s[n]) n++;
    (void)write(1, s, n);
}
int main(void) {
    say("main:enter\n");
    if (dep_fn() != 7) return 2;
    void *h = dlopen("./libplug.so", RTLD_NOW);
    if (!h) return 3;
    int (*pf)(void) = (int (*)(void))dlsym(h, "plug_fn");
    if (!pf || pf() != 13) return 4;
    say("main:before_dlclose\n");
    if (dlclose(h) != 0) return 5;
    say("main:exit\n");
    return 0;
}
"#;
    let lflag = format!("-L{}", d.display());
    let prog = cc_libc_prog(&tc, &d, "prog_life", prog_src, &["-Wl,--no-as-needed", &lflag, "-ldep"]);
    let lp = format!("{}:{}", d.display(), tc.niji.display());
    let o = run_in(&d, &prog, &[("LD_LIBRARY_PATH", &lp), ("LD_AUDIT", "./libaud_life.so")], &[]);
    assert_eq!(o.status.code(), Some(0), "lifecycle: {o:?}");
    assert!(o.stderr.is_empty(), "lifecycle stderr: {o:?}");
    let out = stdout_str(&o);
    let lines: Vec<&str> = out.lines().collect();
    assert!(!lines.iter().any(|l| l.starts_with("err:")), "audit invariant error:\n{out}");

    let pos = |needle: &str| {
        lines
            .iter()
            .position(|&l| l == needle)
            .unwrap_or_else(|| panic!("missing line {needle:?} in:\n{out}"))
    };
    let pos_after = |needle: &str, after: usize| {
        lines
            .iter()
            .enumerate()
            .skip(after + 1)
            .find(|&(_, &l)| l == needle)
            .map(|(i, _)| i)
            .unwrap_or_else(|| panic!("missing line {needle:?} after index {after} in:\n{out}"))
    };

    // Startup ordering: la_version -> la_objopen(prog) -> ADD -> la_objopen(dep, libc) -> CONSISTENT -> la_preinit -> ctor:dep -> main:enter
    let i_ver = pos("la_version:2");
    let i_open_prog = pos("la_objopen:prog");
    let i_add0 = pos("la_activity:ADD");
    let i_open_dep = pos("la_objopen:dep");
    let i_open_libc = pos("la_objopen:libc");
    let i_cons0 = pos("la_activity:CONSISTENT");
    let i_preinit = pos("la_preinit");
    let i_ctor_dep = pos("ctor:dep");
    let i_main = pos("main:enter");
    assert!(i_ver < i_open_prog && i_open_prog < i_add0, "startup head:\n{out}");
    assert!(i_add0 < i_open_dep && i_add0 < i_open_libc, "objopen inside ADD:\n{out}");
    assert!(i_open_dep < i_cons0 && i_open_libc < i_cons0, "objopen before CONSISTENT:\n{out}");
    assert!(i_cons0 < i_preinit && i_preinit < i_ctor_dep && i_ctor_dep < i_main, "preinit before ctors:\n{out}");

    // dlopen ordering: main:enter -> ADD -> la_objopen:plug -> CONSISTENT -> ctor:plug -> main:before_dlclose
    let i_add1 = pos_after("la_activity:ADD", i_main);
    let i_open_plug = pos_after("la_objopen:plug", i_add1);
    let i_cons1 = pos_after("la_activity:CONSISTENT", i_open_plug);
    let i_ctor_plug = pos_after("ctor:plug", i_cons1);
    let i_before_close = pos_after("main:before_dlclose", i_ctor_plug);
    assert!(i_main < i_add1 && i_add1 < i_open_plug && i_open_plug < i_cons1 && i_cons1 < i_ctor_plug && i_ctor_plug < i_before_close, "dlopen order:\n{out}");

    // dlclose ordering: main:before_dlclose -> dtor:plug -> DELETE -> la_objclose:plug -> CONSISTENT -> main:exit
    let i_dtor_plug = pos_after("dtor:plug", i_before_close);
    let i_del1 = pos_after("la_activity:DELETE", i_dtor_plug);
    let i_close_plug = pos_after("la_objclose:plug", i_del1);
    let i_cons2 = pos_after("la_activity:CONSISTENT", i_close_plug);
    let i_main_exit = pos_after("main:exit", i_cons2);
    assert!(i_before_close < i_dtor_plug && i_dtor_plug < i_del1 && i_del1 < i_close_plug && i_close_plug < i_cons2 && i_cons2 < i_main_exit, "dlclose order:\n{out}");

    // Process teardown ordering: main:exit -> dtor:dep -> DELETE -> la_objclose:prog -> CONSISTENT
    let i_dtor_dep = pos_after("dtor:dep", i_main_exit);
    let i_del2 = pos_after("la_activity:DELETE", i_dtor_dep);
    let i_close_prog = pos_after("la_objclose:prog", i_del2);
    let i_cons3 = pos_after("la_activity:CONSISTENT", i_close_prog);
    assert!(i_main_exit < i_dtor_dep && i_dtor_dep < i_del2 && i_del2 < i_close_prog && i_close_prog < i_cons3, "teardown order:\n{out}");
}

/// s27_2_c_0: `la_objsearch` redirects both startup `DT_NEEDED` and `dlopen` library loads to
/// alternate DSOs, and returning `NULL` causes `dlopen` to skip loading cleanly.
#[test]
fn ld_audit_objsearch_redirect_and_null_skip() {
    let Some(tc) = toolchain(true) else { return };
    let s = Scratch::dir_in(&target(), "ld-audit-objsearch");
    let d = s.to_path_buf();

    cc_nostdlib(&d, "lib1/libdep.so", "int dep_val(void) { return 1; }\n", &["-fPIC", "-shared", "-Wl,-soname,libdep.so"]);
    cc_nostdlib(&d, "lib2/libalt.so", "int dep_val(void) { return 77; }\n", &["-fPIC", "-shared", "-Wl,-soname,libalt.so"]);
    cc_nostdlib(&d, "lib1/libplug_a.so", "int plug_val(void) { return 11; }\n", &["-fPIC", "-shared", "-Wl,-soname,libplug_a.so"]);
    cc_nostdlib(&d, "lib2/libplug_b.so", "int plug_val(void) { return 88; }\n", &["-fPIC", "-shared", "-Wl,-soname,libplug_b.so"]);
    cc_nostdlib(&d, "lib1/libskip.so", "int skip_val(void) { return 99; }\n", &["-fPIC", "-shared", "-Wl,-soname,libskip.so"]);

    let aud_src = format!(
        r#"{AUDIT_RT}
unsigned int la_version(unsigned int v) {{ return v; }}

char *la_objsearch(const char *name, unsigned long *cookie, unsigned int flag) {{
    (void)cookie;
    if ((flag & LA_SER_ORIG) != 0) {{
        if (seq(name, "libdep.so")) {{
            put_line("objsearch:redirect_dep");
            return "./lib2/libalt.so";
        }}
        if (seq(name, "libplug_a.so")) {{
            put_line("objsearch:redirect_plug");
            return "./lib2/libplug_b.so";
        }}
        if (seq(name, "libskip.so")) {{
            put_line("objsearch:skip_libskip");
            return (char *)0;
        }}
    }}
    return (char *)name;
}}
"#
    );
    cc_nostdlib(&d, "libaud_search.so", &aud_src, &["-fPIC", "-shared"]);

    let prog_src = r#"
#include <dlfcn.h>
#include <stdio.h>
extern int dep_val(void);
int main(void) {
    printf("dep:%d\n", dep_val());
    void *h = dlopen("libplug_a.so", RTLD_NOW);
    if (!h) { printf("err:plug\n"); return 2; }
    int (*pf)(void) = (int (*)(void))dlsym(h, "plug_val");
    printf("plug:%d\n", pf ? pf() : -1);
    dlclose(h);
    void *s = dlopen("libskip.so", RTLD_NOW);
    printf("skip:%s\n", s ? "loaded" : "null");
    return s ? 3 : 0;
}
"#;
    let lflag = format!("-L{}", d.join("lib1").display());
    let prog = cc_libc_prog(&tc, &d, "prog_search", prog_src, &["-Wl,--no-as-needed", &lflag, "-ldep"]);
    let lp = format!("{}:{}", d.join("lib1").display(), tc.niji.display());

    // Without auditor: loads original `libdep.so` (1) and `libplug_a.so` (11).
    let o0 = run_in(&d, &prog, &[("LD_LIBRARY_PATH", &lp)], &[]);
    assert_eq!(o0.status.code(), Some(3), "without auditor libskip loads: {o0:?}");
    let out0 = stdout_str(&o0);
    assert!(out0.contains("dep:1\n") && out0.contains("plug:11\n") && out0.contains("skip:loaded\n"), "{out0}");

    // With auditor: redirects `libdep.so` -> 77, `libplug_a.so` -> 88, skips `libskip.so` -> NULL.
    let o1 = run_in(&d, &prog, &[("LD_LIBRARY_PATH", &lp), ("LD_AUDIT", "./libaud_search.so")], &[]);
    assert_eq!(o1.status.code(), Some(0), "with objsearch auditor: {o1:?}");
    assert!(o1.stderr.is_empty(), "objsearch stderr: {o1:?}");
    let out1 = stdout_str(&o1);
    assert!(
        out1.contains("objsearch:redirect_dep\n")
            && out1.contains("objsearch:redirect_plug\n")
            && out1.contains("objsearch:skip_libskip\n")
            && out1.contains("dep:77\n")
            && out1.contains("plug:88\n")
            && out1.contains("skip:null\n"),
        "unexpected objsearch output:\n{out1}"
    );
}

/// s27_2_c_0: `la_symbind64` redirects target function addresses across eager (`-z now`), lazy
/// PLT (`-z lazy`), and `dlsym` (`LA_SYMB_DLSYM`), supports chained auditors (`LA_SYMB_ALTVALUE`),
/// honors `LA_SYMB_NOPLTENTER`/`LA_SYMB_NOPLTEXIT`, and obeys `LA_FLG_BINDFROM`/`LA_FLG_BINDTO`.
#[test]
fn ld_audit_symbind64_redirect_eager_lazy_dlsym_and_chaining() {
    let Some(tc) = toolchain(true) else { return };
    let s = Scratch::dir_in(&target(), "ld-audit-symbind");
    let d = s.to_path_buf();

    cc_nostdlib(&d, "libtarget.so", "int target_fn(void) { return 10; }\n", &["-fPIC", "-shared", "-Wl,-soname,libtarget.so"]);
    cc_nostdlib(&d, "libplug_sym.so", "int plug_target(void) { return 20; }\n", &["-fPIC", "-shared", "-Wl,-soname,libplug_sym.so"]);

    // Auditor 1: redirects `target_fn` -> 42 and `plug_target` -> 43 (checking `LA_SYMB_DLSYM`).
    let aud1_src = format!(
        r#"{AUDIT_RT}
static int alt_target_1(void) {{ return 42; }}
static int alt_plug_1(void) {{ return 43; }}

unsigned int la_version(unsigned int v) {{ return v; }}
unsigned int la_objopen(struct link_map_t *map, long lmid, unsigned long *cookie) {{
    (void)map; (void)lmid;
    *cookie = 1;
    return LA_FLG_BINDTO | LA_FLG_BINDFROM;
}}
unsigned long la_symbind64(Elf64_Sym_t *sym, unsigned int ndx, unsigned long *refcook,
                           unsigned long *defcook, unsigned int *flags, const char *symname) {{
    (void)ndx; (void)refcook; (void)defcook;
    *flags |= LA_SYMB_NOPLTENTER | LA_SYMB_NOPLTEXIT;
    if (seq(symname, "target_fn")) {{
        put_line("aud1:bind:target_fn");
        return (unsigned long)&alt_target_1;
    }}
    if (seq(symname, "plug_target")) {{
        if ((*flags & LA_SYMB_DLSYM) != 0) put_line("aud1:dlsym_flag:ok");
        return (unsigned long)&alt_plug_1;
    }}
    return sym->st_value;
}}
"#
    );
    cc_nostdlib(&d, "libaud_sb1.so", &aud1_src, &["-fPIC", "-shared"]);

    // Auditor 2: chained after Auditor 1; verifies `LA_SYMB_ALTVALUE` and redirects to 99.
    let aud2_src = format!(
        r#"{AUDIT_RT}
static int alt_target_2(void) {{ return 99; }}

unsigned int la_version(unsigned int v) {{ return v; }}
unsigned int la_objopen(struct link_map_t *map, long lmid, unsigned long *cookie) {{
    (void)map; (void)lmid;
    *cookie = 2;
    return LA_FLG_BINDTO | LA_FLG_BINDFROM;
}}
unsigned long la_symbind64(Elf64_Sym_t *sym, unsigned int ndx, unsigned long *refcook,
                           unsigned long *defcook, unsigned int *flags, const char *symname) {{
    (void)ndx; (void)refcook; (void)defcook;
    if (seq(symname, "target_fn")) {{
        if ((*flags & LA_SYMB_ALTVALUE) != 0) put_line("aud2:altvalue:ok");
        return (unsigned long)&alt_target_2;
    }}
    return sym->st_value;
}}
"#
    );
    cc_nostdlib(&d, "libaud_sb2.so", &aud2_src, &["-fPIC", "-shared"]);

    // Auditor returning 0 from `la_objopen`: must NEVER receive `la_symbind64`.
    let aud_nobind_src = format!(
        r#"{AUDIT_RT}
unsigned int la_version(unsigned int v) {{ return v; }}
unsigned int la_objopen(struct link_map_t *map, long lmid, unsigned long *cookie) {{
    (void)map; (void)lmid;
    *cookie = 3;
    return 0;
}}
unsigned long la_symbind64(Elf64_Sym_t *sym, unsigned int ndx, unsigned long *refcook,
                           unsigned long *defcook, unsigned int *flags, const char *symname) {{
    (void)ndx; (void)refcook; (void)defcook; (void)flags; (void)symname;
    put_line("err:nobind_called");
    return sym->st_value;
}}
"#
    );
    cc_nostdlib(&d, "libaud_nobind.so", &aud_nobind_src, &["-fPIC", "-shared"]);

    let prog_src = r#"
#include <dlfcn.h>
#include <stdio.h>
#include <unistd.h>
extern int target_fn(void);
static void say(const char *s) {
    unsigned long n = 0;
    while (s[n]) n++;
    (void)write(1, s, n);
}
int main(void) {
    say("main:before_call\n");
    int v = target_fn();
    printf("target:%d\n", v);
    fflush(stdout);
    void *h = dlopen("./libplug_sym.so", RTLD_NOW);
    if (!h) return 2;
    int (*pf)(void) = (int (*)(void))dlsym(h, "plug_target");
    if (!pf) return 3;
    printf("dlsym:%d\n", pf());
    fflush(stdout);
    dlclose(h);
    return 0;
}
"#;
    let lflag = format!("-L{}", d.display());
    let prog_now = cc_libc_prog(&tc, &d, "prog_now", prog_src, &["-Wl,-z,now", "-Wl,--no-as-needed", &lflag, "-ltarget"]);
    let prog_lazy = cc_libc_prog(&tc, &d, "prog_lazy", prog_src, &["-Wl,-z,lazy", "-Wl,--no-as-needed", &lflag, "-ltarget"]);
    let lp = format!("{}:{}", d.display(), tc.niji.display());

    // 1. Eager (`-z now`): `la_symbind64` runs BEFORE `main:before_call` and redirects `target_fn` -> 42.
    let o = run_in(&d, &prog_now, &[("LD_LIBRARY_PATH", &lp), ("LD_AUDIT", "./libaud_sb1.so")], &[]);
    assert_eq!(o.status.code(), Some(0), "eager symbind: {o:?}");
    let out = stdout_str(&o);
    let i_bind = out.find("aud1:bind:target_fn").expect("eager bind missing");
    let i_main = out.find("main:before_call").expect("main missing");
    assert!(i_bind < i_main, "eager bind must run before main:\n{out}");
    assert!(out.contains("target:42\n") && out.contains("aud1:dlsym_flag:ok\n") && out.contains("dlsym:43\n"), "{out}");

    // 2. Lazy PLT (`-z lazy`): `la_symbind64` runs AFTER `main:before_call` on first PLT call and redirects -> 42.
    let o = run_in(&d, &prog_lazy, &[("LD_LIBRARY_PATH", &lp), ("LD_AUDIT", "./libaud_sb1.so")], &[]);
    assert_eq!(o.status.code(), Some(0), "lazy symbind: {o:?}");
    let out = stdout_str(&o);
    let i_bind = out.find("aud1:bind:target_fn").expect("lazy bind missing");
    let i_main = out.find("main:before_call").expect("main missing");
    assert!(i_main < i_bind, "lazy bind must fire after main starts:\n{out}");
    assert!(out.contains("target:42\n") && out.contains("aud1:dlsym_flag:ok\n") && out.contains("dlsym:43\n"), "{out}");

    // 3. Chained auditors: aud1 -> 42, aud2 sees `LA_SYMB_ALTVALUE` and redirects -> 99.
    let o = run_in(&d, &prog_now, &[("LD_LIBRARY_PATH", &lp), ("LD_AUDIT", "./libaud_sb1.so:./libaud_sb2.so")], &[]);
    assert_eq!(o.status.code(), Some(0), "chained symbind: {o:?}");
    let out = stdout_str(&o);
    assert!(out.contains("aud1:bind:target_fn\n") && out.contains("aud2:altvalue:ok\n") && out.contains("target:99\n"), "{out}");

    // 4. `LA_FLG_BINDFROM`/`LA_FLG_BINDTO` gating: auditor returning 0 from `la_objopen` gets zero `la_symbind64`.
    let o = run_in(&d, &prog_now, &[("LD_LIBRARY_PATH", &lp), ("LD_AUDIT", "./libaud_nobind.so")], &[]);
    assert_eq!(o.status.code(), Some(0), "nobind: {o:?}");
    let out = stdout_str(&o);
    assert!(!out.contains("err:nobind_called"), "la_symbind64 must not run when flags == 0:\n{out}");
    assert!(out.contains("target:10\n") && out.contains("dlsym:20\n"), "{out}");
}

/// s27_2_c_0: audit modules run in isolated link-map namespaces so global symbols defined in an
/// audit module do not interpose on the program or its dependencies, and vice versa.
#[test]
fn ld_audit_namespace_isolation() {
    let Some(tc) = toolchain(false) else { return };
    let s = Scratch::dir_in(&target(), "ld-audit-ns");
    let d = s.to_path_buf();
    let interp = format!("-Wl,--dynamic-linker={}", tc.ld.display());

    cc_nostdlib(&d, "libdep_ns.so", "int shared_symbol(void) { return 123; }\n", &["-fPIC", "-shared", "-Wl,-soname,libdep_ns.so"]);

    let aud_src = format!(
        r#"{AUDIT_RT}
int shared_symbol(void) {{ return 777; }}
unsigned int la_version(unsigned int v) {{
    put_u64("aud:sym=", (unsigned long)shared_symbol());
    return v;
}}
void la_preinit(unsigned long *cookie) {{
    (void)cookie;
    put_u64("aud:preinit_sym=", (unsigned long)shared_symbol());
}}
"#
    );
    cc_nostdlib(&d, "libaud_ns.so", &aud_src, &["-fPIC", "-shared"]);

    let prog_src = format!(
        r#"{AUDIT_RT}
extern int shared_symbol(void);
void start_c(void) {{
    put_u64("prog:sym=", (unsigned long)shared_symbol());
    sys3(231, 0, 0, 0);
}}
__asm__(".globl _start\n_start:\n\tand $-16, %rsp\n\tcall start_c\n\thlt\n");
"#
    );
    let lflag = format!("-L{}", d.display());
    let prog = cc_nostdlib(&d, "prog_ns", &prog_src, &["-fPIE", "-pie", &interp, "-Wl,--no-as-needed", &lflag, "-ldep_ns"]);

    let o = run_in(&d, &prog, &[("LD_LIBRARY_PATH", d.to_str().unwrap()), ("LD_AUDIT", "./libaud_ns.so")], &[]);
    assert_eq!(o.status.code(), Some(0), "namespace isolation: {o:?}");
    assert!(o.stderr.is_empty(), "namespace isolation stderr: {o:?}");
    assert_eq!(stdout_str(&o), "aud:sym=777\naud:preinit_sym=777\nprog:sym=123\n");
}

/// s27_2_c_0: `AT_SECURE` filtering for `LD_AUDIT` and `DT_AUDIT` (threat model rules 1 and 6):
/// in a set-group-ID process, audit names containing `/` are skipped silently, bare names not in
/// trusted setuid directories are skipped silently (even with `LD_LIBRARY_PATH`), and `LD_AUDIT`
/// is stripped from the child environment.
#[test]
fn ld_audit_secure_mode_filtering() {
    let Some(tc) = toolchain(false) else { return };
    let id = |a: &str| String::from_utf8(Command::new("id").arg(a).output().unwrap().stdout).unwrap();
    let primary = id("-g").trim().to_owned();
    let Some(group) = id("-G").split_whitespace().find(|g| *g != primary).map(str::to_owned) else {
        eprintln!("SKIP: the user has no supplementary group (a set-group-ID file needs one without root)");
        return;
    };
    let s = Scratch::dir_in(&target(), "ld-audit-secure");
    let d = s.to_path_buf();
    let interp = format!("-Wl,--dynamic-linker={}", tc.ld.display());

    let aud_src = format!(
        r#"{AUDIT_RT}
unsigned int la_version(unsigned int v) {{
    put_line("audit:SHOULD_NOT_LOAD");
    return v;
}}
"#
    );
    cc_nostdlib(&d, "libaud_sec.so", &aud_src, &["-fPIC", "-shared"]);

    let prog_src = format!(
        r#"{AUDIT_RT}
void start_c(long *sp) {{
    long argc = sp[0];
    char **argv = (char **)(sp + 1);
    char **envp = argv + argc + 1;
    char **e = envp;
    while (*e) e++;
    long *aux = (long *)(e + 1);
    long secure = 0;
    for (; aux[0]; aux += 2) {{
        if (aux[0] == 23) secure = aux[1];
    }}
    put_u64("secure:", (unsigned long)secure);
    for (e = envp; *e; e++) {{
        if ((*e)[0] == 'L' && (*e)[1] == 'D' && (*e)[2] == '_') put_kv("env:", *e);
    }}
    put_line("prog:ok");
    sys3(231, 0, 0, 0);
}}
__asm__(".globl _start\n_start:\n\tmov %rsp, %rdi\n\tand $-16, %rsp\n\tcall start_c\n\thlt\n");
"#
    );
    let prog = cc_nostdlib(&d, "prog_sec", &prog_src, &["-fPIE", "-pie", &interp]);
    let prog_dt = cc_nostdlib(&d, "prog_sec_dt", &prog_src, &["-fPIE", "-pie", &interp, "-Wl,--audit=./libaud_sec.so"]);

    for bin in [&prog, &prog_dt] {
        assert!(Command::new("chgrp").arg(&group).arg(bin).status().unwrap().success());
        assert!(Command::new("chmod").arg("g+s").arg(bin).status().unwrap().success());
    }

    // 1. `LD_AUDIT` with `/` in secure mode: skipped silently, stripped from child `environ`.
    let o = run_in(&d, &prog, &[("LD_AUDIT", "./libaud_sec.so")], &[]);
    assert_eq!(o.status.code(), Some(0), "secure slash LD_AUDIT: {o:?}");
    let out = stdout_str(&o);
    if out.contains("secure:0\n") {
        eprintln!("SKIP: the kernel did not set AT_SECURE (filesystem ignores set-group-ID here)");
        return;
    }
    assert!(out.contains("secure:1\n") && out.contains("prog:ok\n"), "{out}");
    assert!(!out.contains("audit:SHOULD_NOT_LOAD"), "slash LD_AUDIT loaded in AT_SECURE:\n{out}");
    assert!(!out.contains("env:LD_AUDIT="), "LD_AUDIT leaked into secure child environ:\n{out}");
    assert!(o.stderr.is_empty(), "secure LD_AUDIT must skip silently: {o:?}");

    // 2. Bare `LD_AUDIT` with `LD_LIBRARY_PATH`: untrusted dir ignored, skipped silently.
    let o = run_in(&d, &prog, &[("LD_LIBRARY_PATH", d.to_str().unwrap()), ("LD_AUDIT", "libaud_sec.so")], &[]);
    assert_eq!(o.status.code(), Some(0), "secure bare LD_AUDIT: {o:?}");
    let out = stdout_str(&o);
    assert!(out.contains("secure:1\n") && out.contains("prog:ok\n") && !out.contains("audit:SHOULD_NOT_LOAD"), "{out}");
    assert!(o.stderr.is_empty(), "secure bare LD_AUDIT stderr: {o:?}");

    // 3. `DT_AUDIT` with `/` in setgid binary: skipped silently.
    let o = run_in(&d, &prog_dt, &[], &[]);
    assert_eq!(o.status.code(), Some(0), "secure DT_AUDIT slash: {o:?}");
    let out = stdout_str(&o);
    assert!(out.contains("secure:1\n") && out.contains("prog:ok\n") && !out.contains("audit:SHOULD_NOT_LOAD"), "{out}");
    assert!(o.stderr.is_empty(), "secure DT_AUDIT stderr: {o:?}");
}

/// s27_2_c_0: `la_objopen` runs for each object before its transitive `DT_NEEDED` dependencies are
/// searched, so `la_objsearch` receives the requesting object's initialized cookie at both startup
/// (`prog -> liba -> libb`) and `dlopen` (`dlopen(libx) -> liby`).
#[test]
fn ld_audit_transitive_objsearch_cookies() {
    let Some(tc) = toolchain(true) else { return };
    let s = Scratch::dir_in(&target(), "ld-audit-trans-cookie");
    let d = s.to_path_buf();
    let lflag = format!("-L{}", d.display());

    cc_nostdlib(&d, "libtb.so", "int tb_val(void) { return 3; }\n", &["-fPIC", "-shared", "-Wl,-soname,libtb.so"]);
    cc_nostdlib(
        &d,
        "libta.so",
        "extern int tb_val(void); int ta_val(void) { return tb_val() + 4; }\n",
        &["-fPIC", "-shared", "-Wl,-soname,libta.so", "-Wl,--no-as-needed", &lflag, "-ltb"],
    );
    cc_nostdlib(&d, "libty.so", "int ty_val(void) { return 5; }\n", &["-fPIC", "-shared", "-Wl,-soname,libty.so"]);
    cc_nostdlib(
        &d,
        "libtx.so",
        "extern int ty_val(void); int tx_val(void) { return ty_val() + 6; }\n",
        &["-fPIC", "-shared", "-Wl,-soname,libtx.so", "-Wl,--no-as-needed", &lflag, "-lty"],
    );

    let aud_src = format!(
        r#"{AUDIT_RT}
static unsigned long next_id = 100;
static unsigned long cookie_ta = 0;
static unsigned long cookie_tx = 0;
unsigned int la_version(unsigned int v) {{ return v; }}
unsigned int la_objopen(struct link_map_t *map, long lmid, unsigned long *cookie) {{
    (void)lmid;
    unsigned long id = next_id++;
    *cookie = id;
    const char *nm = map && map->l_name ? map->l_name : "";
    if (ends_with(nm, "libta.so")) cookie_ta = id;
    if (ends_with(nm, "libtx.so")) cookie_tx = id;
    return 0;
}}
char *la_objsearch(const char *name, unsigned long *cookie, unsigned int flag) {{
    if (flag == LA_SER_ORIG && seq(name, "libtb.so")) {{
        if (*cookie != 0 && *cookie == cookie_ta) put_line("search:tb:ok");
        else put_u64("err:tb_cookie=", *cookie);
    }}
    if (flag == LA_SER_ORIG && seq(name, "libty.so")) {{
        if (*cookie != 0 && *cookie == cookie_tx) put_line("search:ty:ok");
        else put_u64("err:ty_cookie=", *cookie);
    }}
    return (char *)name;
}}
"#
    );
    cc_nostdlib(&d, "libaud_tc.so", &aud_src, &["-fPIC", "-shared"]);

    let prog_src = r#"
#include <dlfcn.h>
extern int ta_val(void);
int main(void) {
    if (ta_val() != 7) return 2;
    void *h = dlopen("libtx.so", RTLD_NOW);
    if (!h) return 3;
    int (*f)(void) = (int (*)(void))dlsym(h, "tx_val");
    if (!f || f() != 11) return 4;
    dlclose(h);
    return 0;
}
"#;
    let rplink = format!("-Wl,-rpath-link,{}", d.display());
    let prog = cc_libc_prog(&tc, &d, "prog_tc", prog_src, &["-Wl,--no-as-needed", &lflag, &rplink, "-lta"]);
    let lp = format!("{}:{}", d.display(), tc.niji.display());
    let o = run_in(&d, &prog, &[("LD_LIBRARY_PATH", &lp), ("LD_AUDIT", "./libaud_tc.so")], &[]);
    assert_eq!(o.status.code(), Some(0), "transitive cookies: {o:?}");
    let out = stdout_str(&o);
    assert!(!out.contains("err:"), "cookie mismatch:\n{out}");
    assert!(out.contains("search:tb:ok\n") && out.contains("search:ty:ok\n"), "{out}");
}

/// s27_2_c_0: when a libc-linked auditor runs provisional libc init and then declines (`la_version`
/// returns 0), `install_tls` still migrates `PROVISIONAL` libc state so the program's allocator and
/// stdio work normally.
#[test]
fn ld_audit_declining_libc_auditor_preserves_provisional_tls() {
    let Some(tc) = toolchain(true) else { return };
    let s = Scratch::dir_in(&target(), "ld-audit-decline-libc");
    let d = s.to_path_buf();

    let aud_src = r#"
#include <stdlib.h>
#include <string.h>
unsigned int la_version(unsigned int v) {
    (void)v;
    char *p = (char *)malloc(64);
    if (p) {
        memset(p, 0x5a, 64);
        free(p);
    }
    return 0;
}
"#;
    let c_aud = d.join("aud_decline_libc.c");
    std::fs::write(&c_aud, aud_src).unwrap();
    let aud_so = d.join("libaud_decline_libc.so");
    let st = Command::new("cc")
        .args(["-O1", "-fno-stack-protector", "-fcf-protection=none", "-nostdlib", "-fPIC", "-shared", "-Wl,--no-as-needed"])
        .arg(&c_aud)
        .arg(&tc.libc)
        .args(["-lgcc", "-o"])
        .arg(&aud_so)
        .output()
        .unwrap();
    assert!(st.status.success(), "cc aud_decline_libc failed: {st:?}");

    let prog_src = r#"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int main(void) {
    char *p = (char *)malloc(128);
    if (!p) return 2;
    strcpy(p, "declined-ok");
    printf("%s\n", p);
    free(p);
    return 0;
}
"#;
    let prog = cc_libc_prog(&tc, &d, "prog_decline", prog_src, &[]);
    let lp = format!("{}:{}", d.display(), tc.niji.display());
    let o = run_in(&d, &prog, &[("LD_LIBRARY_PATH", &lp), ("LD_AUDIT", "./libaud_decline_libc.so")], &[]);
    assert_eq!(o.status.code(), Some(0), "declining libc auditor: {o:?}");
    assert!(o.stderr.is_empty(), "declining libc auditor stderr: {o:?}");
    assert_eq!(stdout_str(&o), "declined-ok\n");
}

/// s27_2_c_0: re-entering the loader via `dlsym` inside `la_symbind64` during `dlopen` Pass 1 and
/// inside `la_objclose` during `dlclose` succeeds without deadlocking or aliasing loader scratch.
#[test]
fn ld_audit_reentrant_dlsym_in_symbind_and_objclose() {
    let Some(tc) = toolchain(true) else { return };
    let s = Scratch::dir_in(&target(), "ld-audit-reentrant");
    let d = s.to_path_buf();

    cc_nostdlib(&d, "libdep_re.so", "int re_helper(void) { return 33; }\n", &["-fPIC", "-shared", "-Wl,-soname,libdep_re.so"]);
    let lflag = format!("-L{}", d.display());
    cc_nostdlib(
        &d,
        "libplug_re.so",
        "extern int re_helper(void); int plug_call(void) { return re_helper() + 1; }\n",
        &["-fPIC", "-shared", "-Wl,-z,now", "-Wl,-soname,libplug_re.so", "-Wl,--no-as-needed", &lflag, "-ldep_re"],
    );

    let aud_src = format!(
        r#"#define _GNU_SOURCE
#include <dlfcn.h>
{AUDIT_RT}
static int seen_sb = 0;
static int seen_close = 0;
unsigned int la_version(unsigned int v) {{ return v; }}
unsigned int la_objopen(struct link_map_t *map, long lmid, unsigned long *cookie) {{
    (void)lmid;
    const char *nm = map && map->l_name ? map->l_name : "";
    *cookie = ends_with(nm, "libplug_re.so") ? 777UL : 1UL;
    return LA_FLG_BINDTO | LA_FLG_BINDFROM;
}}
unsigned long la_symbind64(Elf64_Sym_t *sym, unsigned int ndx, unsigned long *refcook,
                           unsigned long *defcook, unsigned int *flags, const char *symname) {{
    (void)ndx; (void)defcook; (void)flags;
    if (*refcook == 777UL && seq(symname, "re_helper") && !seen_sb) {{
        seen_sb = 1;
        void *p = dlsym(RTLD_DEFAULT, "re_helper");
        if (p) put_line("reenter:symbind:ok");
    }}
    return sym->st_value;
}}
unsigned int la_objclose(unsigned long *cookie) {{
    if (*cookie == 777UL && !seen_close) {{
        seen_close = 1;
        void *p = dlsym(RTLD_DEFAULT, "re_helper");
        if (p) put_line("reenter:objclose:ok");
    }}
    return 0;
}}
"#
    );
    let c_aud = d.join("aud_re.c");
    std::fs::write(&c_aud, aud_src).unwrap();
    let aud_so = d.join("libaud_re.so");
    let st = Command::new("cc")
        .args(["-O1", "-fno-stack-protector", "-fcf-protection=none", "-nostdlib", "-fPIC", "-shared", "-Wl,--no-as-needed"])
        .arg(&c_aud)
        .arg(&tc.libc)
        .args(["-lgcc", "-o"])
        .arg(&aud_so)
        .output()
        .unwrap();
    assert!(st.status.success(), "cc aud_re failed: {st:?}");

    let prog_src = r#"
#include <dlfcn.h>
extern int re_helper(void);
int main(void) {
    if (re_helper() != 33) return 2;
    void *h = dlopen("./libplug_re.so", RTLD_NOW);
    if (!h) return 3;
    int (*f)(void) = (int (*)(void))dlsym(h, "plug_call");
    if (!f || f() != 34) return 4;
    if (dlclose(h) != 0) return 5;
    return 0;
}
"#;
    let prog = cc_libc_prog(&tc, &d, "prog_re", prog_src, &["-Wl,--no-as-needed", &lflag, "-ldep_re"]);
    let lp = format!("{}:{}", d.display(), tc.niji.display());
    let o = run_in(&d, &prog, &[("LD_LIBRARY_PATH", &lp), ("LD_AUDIT", "./libaud_re.so")], &[]);
    assert_eq!(o.status.code(), Some(0), "reentrant dlsym: {o:?}");
    let out = stdout_str(&o);
    assert!(out.contains("reenter:symbind:ok\n") && out.contains("reenter:objclose:ok\n"), "{out}");
}

/// s27_2_c_0: releasing `STATE` around `la_objsearch` and `la_objopen` allows re-entrant `dlopen`
/// and `dlsym` inside both callbacks without corrupting in-progress slots, non-contiguous sets, or
/// arena strings (both when the outer `dlopen` succeeds and when it fails and rolls back).
#[test]
fn ld_audit_reentrant_dlopen_dlsym_in_objsearch_and_objopen() {
    let Some(tc) = toolchain(true) else { return };
    let s = Scratch::dir_in(&target(), "ld-audit-reenter-open");
    let d = s.to_path_buf();
    let lflag = format!("-L{}", d.display());

    cc_nostdlib(&d, "libbase_h.so", "int base_helper(void) { return 7; }\n", &["-fPIC", "-shared", "-Wl,-soname,libbase_h.so"]);
    cc_nostdlib(&d, "libnested_search.so", "int nested_search_fn(void) { return 21; }\n", &["-fPIC", "-shared", "-Wl,-soname,libnested_search.so"]);
    cc_nostdlib(&d, "libnested_open.so", "int nested_open_fn(void) { return 31; }\n", &["-fPIC", "-shared", "-Wl,-soname,libnested_open.so"]);
    cc_nostdlib(&d, "libnested_survive.so", "int nested_survive_fn(void) { return 55; }\n", &["-fPIC", "-shared", "-Wl,-soname,libnested_survive.so"]);

    // Outer DSO with a DT_NEEDED dependency so a nested dlopen inside la_objopen(libouter) forces
    // non-contiguous slot assignment: [libouter, <nested_open>, libouter_dep].
    cc_nostdlib(&d, "libouter_dep.so", "int outer_dep_fn(void) { return 40; }\n", &["-fPIC", "-shared", "-Wl,-soname,libouter_dep.so"]);
    cc_nostdlib(
        &d,
        "libouter.so",
        "extern int outer_dep_fn(void); int outer_fn(void) { return outer_dep_fn() + 2; }\n",
        &["-fPIC", "-shared", "-Wl,-soname,libouter.so", "-Wl,--no-as-needed", &lflag, "-louter_dep"],
    );

    // Failing outer DSO whose DT_NEEDED cannot be found, causing outer rollback after nested dlopen.
    cc_nostdlib(&d, "libmissing_tmp.so", "int miss_fn(void) { return 1; }\n", &["-fPIC", "-shared", "-Wl,-soname,libmissing_nonexistent.so"]);
    cc_nostdlib(
        &d,
        "libouter_fail.so",
        "extern int miss_fn(void); int fail_outer_fn(void) { return miss_fn(); }\n",
        &["-fPIC", "-shared", "-Wl,-soname,libouter_fail.so", "-Wl,--no-as-needed", &lflag, "-lmissing_tmp"],
    );
    std::fs::remove_file(d.join("libmissing_tmp.so")).unwrap();

    let aud_src = format!(
        r#"#define _GNU_SOURCE
#include <dlfcn.h>
{AUDIT_RT}
static int done_search = 0;
static int done_open = 0;
static int done_fail = 0;
static void *survive_h = (void *)0;
static int (*survive_fn)(void) = (int (*)(void))0;

unsigned int la_version(unsigned int v) {{ return v; }}

char *la_objsearch(const char *name, unsigned long *cookie, unsigned int flag) {{
    (void)cookie;
    if ((flag & LA_SER_ORIG) != 0 && ends_with(name, "libouter.so") && !done_search) {{
        done_search = 1;
        int (*bh)(void) = (int (*)(void))dlsym(RTLD_DEFAULT, "base_helper");
        if (bh && bh() == 7) put_line("search:dlsym:ok");
        void *h = dlopen("./libnested_search.so", RTLD_NOW);
        if (h) {{
            int (*nf)(void) = (int (*)(void))dlsym(h, "nested_search_fn");
            if (nf && nf() == 21) put_line("search:dlopen:ok");
        }}
    }}
    return (char *)name;
}}

unsigned int la_objopen(struct link_map_t *map, long lmid, unsigned long *cookie) {{
    (void)lmid;
    const char *nm = map && map->l_name ? map->l_name : "";
    *cookie = 1;
    if (ends_with(nm, "libouter.so") && !done_open) {{
        done_open = 1;
        int (*bh)(void) = (int (*)(void))dlsym(RTLD_DEFAULT, "base_helper");
        if (bh && bh() == 7) put_line("open:dlsym:ok");
        // Re-opening the outer in-flight object itself must fail cleanly instead of corrupting it.
        if (dlopen("./libouter.so", RTLD_NOW) == (void *)0) put_line("open:self_refused:ok");
        void *h = dlopen("./libnested_open.so", RTLD_NOW);
        if (h) {{
            int (*nf)(void) = (int (*)(void))dlsym(h, "nested_open_fn");
            if (nf && nf() == 31) put_line("open:dlopen:ok");
        }}
    }} else if (ends_with(nm, "libouter_fail.so") && !done_fail) {{
        done_fail = 1;
        survive_h = dlopen("./libnested_survive.so", RTLD_NOW);
        if (survive_h) {{
            survive_fn = (int (*)(void))dlsym(survive_h, "nested_survive_fn");
            if (survive_fn && survive_fn() == 55) put_line("fail_open:nested:ok");
        }}
    }}
    return LA_FLG_BINDTO | LA_FLG_BINDFROM;
}}

unsigned int la_objclose(unsigned long *cookie) {{
    (void)cookie;
    if (survive_fn && survive_h) {{
        Dl_info info;
        if (dladdr((void *)survive_fn, &info) != 0 && info.dli_fname && ends_with(info.dli_fname, "libnested_survive.so")
            && survive_fn() == 55) {{
            put_line("survive:intact:ok");
        }}
        survive_fn = (int (*)(void))0;
    }}
    return 0;
}}
"#
    );
    let c_aud = d.join("aud_reopen.c");
    std::fs::write(&c_aud, aud_src).unwrap();
    let aud_so = d.join("libaud_reopen.so");
    let st = Command::new("cc")
        .args(["-O1", "-fno-stack-protector", "-fcf-protection=none", "-nostdlib", "-fPIC", "-shared", "-Wl,--no-as-needed"])
        .arg(&c_aud)
        .arg(&tc.libc)
        .args(["-lgcc", "-o"])
        .arg(&aud_so)
        .output()
        .unwrap();
    assert!(st.status.success(), "cc aud_reopen failed: {st:?}");

    let prog_src = r#"
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
extern int base_helper(void);
int main(void) {
    if (base_helper() != 7) return 2;
    void *h = dlopen("./libouter.so", RTLD_NOW);
    if (!h) { fprintf(stderr, "outer failed: %s\n", dlerror()); return 3; }
    int (*of)(void) = (int (*)(void))dlsym(h, "outer_fn");
    if (!of || of() != 42) return 4;
    Dl_info info;
    if (dladdr((void *)of, &info) == 0 || !info.dli_fname || !strstr(info.dli_fname, "libouter.so")) return 5;
    if (dlclose(h) != 0) return 6;

    void *hf = dlopen("./libouter_fail.so", RTLD_NOW);
    if (hf != NULL) return 7;
    // Verify the nested library loaded during the failed outer dlopen is still live & intact.
    void *hs = dlopen("./libnested_survive.so", RTLD_NOW | RTLD_NOLOAD);
    if (!hs) { fprintf(stderr, "survive noload failed: %s\n", dlerror()); return 8; }
    int (*sf)(void) = (int (*)(void))dlsym(hs, "nested_survive_fn");
    if (!sf || sf() != 55) return 9;
    if (dladdr((void *)sf, &info) == 0 || !info.dli_fname || !strstr(info.dli_fname, "libnested_survive.so")) return 10;
    if (dlclose(hs) != 0) return 11;
    printf("prog:reenter:ok\n");
    return 0;
}
"#;
    let prog = cc_libc_prog(&tc, &d, "prog_reopen", prog_src, &["-Wl,--no-as-needed", &lflag, "-lbase_h"]);
    let lp = format!("{}:{}", d.display(), tc.niji.display());
    let o = run_in(&d, &prog, &[("LD_LIBRARY_PATH", &lp), ("LD_AUDIT", "./libaud_reopen.so")], &[]);
    assert_eq!(o.status.code(), Some(0), "reentrant objsearch/objopen: {o:?}");
    let out = stdout_str(&o);
    for needle in [
        "search:dlsym:ok\n",
        "search:dlopen:ok\n",
        "open:dlsym:ok\n",
        "open:self_refused:ok\n",
        "open:dlopen:ok\n",
        "fail_open:nested:ok\n",
        "survive:intact:ok\n",
        "prog:reenter:ok\n",
    ] {
        assert!(out.contains(needle), "missing {needle:?} in:\n{out}");
    }
}

/// s27_2_c_0: because `STATE` is released around `la_objopen`, an auditor acquiring a libc lock
/// (`flockfile(stdout)`) inside `la_objopen` while another thread holds that lock and enters
/// `lazy::resolve` does not suffer an AB-BA deadlock.
#[test]
fn ld_audit_no_abba_deadlock_between_objopen_and_lazy_bind() {
    let Some(tc) = toolchain(true) else { return };
    let s = Scratch::dir_in(&target(), "ld-audit-abba");
    let d = s.to_path_buf();
    let lflag = format!("-L{}", d.display());

    cc_nostdlib(&d, "libpeer_lazy.so", "int peer_lazy_fn(void) { return 88; }\n", &["-fPIC", "-shared", "-Wl,-soname,libpeer_lazy.so"]);
    cc_nostdlib(&d, "libabba_plug.so", "int abba_plug_fn(void) { return 12; }\n", &["-fPIC", "-shared", "-Wl,-soname,libabba_plug.so"]);

    let aud_src = format!(
        r#"#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
{AUDIT_RT}
static int hooked = 0;
unsigned int la_version(unsigned int v) {{ return v; }}
unsigned int la_objopen(struct link_map_t *map, long lmid, unsigned long *cookie) {{
    (void)lmid;
    *cookie = 1;
    const char *nm = map && map->l_name ? map->l_name : "";
    if (ends_with(nm, "libabba_plug.so") && !hooked) {{
        hooked = 1;
        const char *fd_s = getenv("ABBA_SIGNAL_FD");
        if (fd_s) {{
            int wfd = atoi(fd_s);
            char b = 'X';
            (void)write(wfd, &b, 1);
            flockfile(stdout);
            funlockfile(stdout);
            put_line("abba:objopen:unlocked");
        }}
    }}
    return 0;
}}
"#
    );
    let c_aud = d.join("aud_abba.c");
    std::fs::write(&c_aud, aud_src).unwrap();
    let aud_so = d.join("libaud_abba.so");
    let st = Command::new("cc")
        .args(["-O1", "-fno-stack-protector", "-fcf-protection=none", "-nostdlib", "-fPIC", "-shared", "-Wl,--no-as-needed"])
        .arg(&c_aud)
        .arg(&tc.libc)
        .args(["-lgcc", "-o"])
        .arg(&aud_so)
        .output()
        .unwrap();
    assert!(st.status.success(), "cc aud_abba failed: {st:?}");

    let prog_src = r#"
#include <dlfcn.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
extern int peer_lazy_fn(void);
static int p_locked[2];
static int p_in_open[2];
static int lazy_res = 0;

static void *worker(void *arg) {
    (void)arg;
    flockfile(stdout);
    char b = 'L';
    (void)write(p_locked[1], &b, 1);
    // Wait until main thread has entered la_objopen and is blocking on stdout's lock.
    (void)read(p_in_open[0], &b, 1);
    // Resolve a lazy PLT entry (acquiring STATE) while holding stdout's lock.
    lazy_res = peer_lazy_fn();
    funlockfile(stdout);
    return NULL;
}

int main(void) {
    if (pipe(p_locked) != 0 || pipe(p_in_open) != 0) return 2;
    char fd_buf[32];
    snprintf(fd_buf, sizeof(fd_buf), "%d", p_in_open[1]);
    setenv("ABBA_SIGNAL_FD", fd_buf, 1);
    pthread_t th;
    if (pthread_create(&th, NULL, worker, NULL) != 0) return 3;
    char b = 0;
    if (read(p_locked[0], &b, 1) != 1) return 4;
    void *h = dlopen("./libabba_plug.so", RTLD_NOW);
    if (!h) return 5;
    if (pthread_join(th, NULL) != 0) return 6;
    if (lazy_res != 88) return 7;
    dlclose(h);
    puts("abba:done");
    return 0;
}
"#;
    let prog = cc_libc_prog(
        &tc,
        &d,
        "prog_abba",
        prog_src,
        &["-Wl,-z,lazy", "-Wl,--no-as-needed", &lflag, "-lpeer_lazy"],
    );
    let lp = format!("{}:{}", d.display(), tc.niji.display());
    let o = run_in(&d, &prog, &[("LD_LIBRARY_PATH", &lp), ("LD_AUDIT", "./libaud_abba.so")], &[]);
    assert_eq!(o.status.code(), Some(0), "abba deadlock check failed: {o:?}");
    let out = stdout_str(&o);
    assert!(out.contains("abba:objopen:unlocked\n") && out.contains("abba:done\n"), "{out}");
}

/// s27_2_c_0: `la_symbind64` redirection of Pass 1 relocations inside a `DF_TEXTREL` `dlopen`ed DSO
/// reopens read-execute text segments without SIGSEGV, writes redirected targets, and reports
/// relocation overflow cleanly when a 32-bit `R_X86_64_PC32` redirect exceeds `i32` range.
#[test]
fn ld_audit_dlopen_textrel_redirect_and_pc32_overflow() {
    let Some(tc) = toolchain(true) else { return };
    let s = Scratch::dir_in(&target(), "ld-audit-textrel");
    let d = s.to_path_buf();

    // 1. 8-byte R_X86_64_64 relocation inside read-execute `.text` (`DF_TEXTREL`).
    let tr64_src = r#"
int tr_target_64(void) { return 19; }
__asm__(".text\n.globl tr_word_64\n.type tr_word_64,@object\ntr_word_64: .quad tr_target_64\n.size tr_word_64, 8\n");
extern int (*tr_word_64)(void);
int call_tr_64(void) { return tr_word_64(); }
"#;
    cc_nostdlib(&d, "libtr64.so", tr64_src, &["-fPIC", "-shared", "-Wl,-z,notext", "-Wl,-soname,libtr64.so"]);

    // 2. 4-byte R_X86_64_PC32 relocation inside read-execute `.text` (`DF_TEXTREL`):
    //    link as `.quad tr_pc32_sym` then retag that single Elf64_Rela entry's r_type from
    //    R_X86_64_64 (1) to R_X86_64_PC32 (2) so GNU ld accepts the shared object.
    let tr32_src = r#"
__asm__(
    ".text\n"
    ".p2align 4\n"
    ".globl tr_pc32_sym\n"
    ".type tr_pc32_sym,@function\n"
    ".Ltr_pc32_local:\n"
    "tr_pc32_sym:\n"
    "  movl $23, %eax\n"
    "  ret\n"
    ".p2align 4\n"
    ".globl tr_pc32_slot\n"
    ".type tr_pc32_slot,@object\n"
    ".Ltr_pc32_slot:\n"
    "tr_pc32_slot:\n"
    "  .quad tr_pc32_sym\n"
    ".size tr_pc32_slot, 8\n"
    ".globl read_pc32_disp\n"
    ".type read_pc32_disp,@function\n"
    "read_pc32_disp:\n"
    "  movl .Ltr_pc32_slot(%rip), %eax\n"
    "  ret\n"
    ".globl pc32_delta_base\n"
    ".type pc32_delta_base,@function\n"
    "pc32_delta_base:\n"
    "  leaq .Ltr_pc32_local(%rip), %rax\n"
    "  leaq .Ltr_pc32_slot(%rip), %rdx\n"
    "  subq %rdx, %rax\n"
    "  ret\n"
);
"#;
    let tr32_path = cc_nostdlib(&d, "libtr32.so", tr32_src, &["-fPIC", "-shared", "-Wl,-z,notext", "-Wl,-soname,libtr32.so"]);
    {
        let mut raw = std::fs::read(&tr32_path).unwrap();
        let elf = niji_ld::elf::Elf::parse::<Native>(&raw).unwrap();
        let dynm = elf.dynamic().unwrap().unwrap();
        let rela_vaddr = dynm.get(niji_ld::elf::dt::RELA).unwrap();
        let rela_sz = dynm.get(niji_ld::elf::dt::RELASZ).unwrap();
        // Convert RELA vaddr to file offset via its containing PT_LOAD.
        let load = elf
            .program_headers()
            .find(|p| p.p_type == niji_ld::elf::pt::LOAD && p.vaddr <= rela_vaddr && rela_vaddr < p.vaddr + p.filesz)
            .unwrap();
        let rela_off = (load.offset + (rela_vaddr - load.vaddr)) as usize;
        let sym_obj = niji_ld::symbols::Object::new(dynm).unwrap();
        let slot_req = niji_ld::symbols::Request::new(b"tr_pc32_slot", niji_ld::symbols::Want::Default);
        let slot_vaddr = sym_obj.lookup(&slot_req).unwrap().unwrap().st.value;
        let mut patched = 0usize;
        for off in (rela_off..rela_off + rela_sz as usize).step_by(24) {
            let r_offset = u64::from_le_bytes(raw[off..off + 8].try_into().unwrap());
            let r_info = u64::from_le_bytes(raw[off + 8..off + 16].try_into().unwrap());
            if r_offset == slot_vaddr && (r_info & 0xffff_ffff) == 1 {
                let new_info = (r_info & !0xffff_ffff) | 2; // R_X86_64_PC32
                raw[off + 8..off + 16].copy_from_slice(&new_info.to_le_bytes());
                patched += 1;
            }
        }
        assert_eq!(patched, 1, "expected exactly one R_X86_64_64 entry at tr_pc32_slot");
        std::fs::write(&tr32_path, &raw).unwrap();
    }

    let aud_src = format!(
        r#"#include <stdlib.h>
{AUDIT_RT}
static int alt_tr_64(void) {{ return 91; }}
unsigned int la_version(unsigned int v) {{ return v; }}
unsigned int la_objopen(struct link_map_t *map, long lmid, unsigned long *cookie) {{
    (void)map; (void)lmid;
    *cookie = 1;
    return LA_FLG_BINDTO | LA_FLG_BINDFROM;
}}
unsigned long la_symbind64(Elf64_Sym_t *sym, unsigned int ndx, unsigned long *refcook,
                           unsigned long *defcook, unsigned int *flags, const char *symname) {{
    (void)ndx; (void)refcook; (void)defcook; (void)flags;
    if (seq(symname, "tr_target_64")) {{
        return (unsigned long)&alt_tr_64;
    }}
    if (seq(symname, "tr_pc32_sym")) {{
        const char *mode = getenv("TR32_MODE");
        if (mode && seq(mode, "overflow")) {{
            return sym->st_value + 0x100000000UL;
        }}
        return sym->st_value + 32UL;
    }}
    return sym->st_value;
}}
"#
    );
    let c_aud = d.join("aud_tr.c");
    std::fs::write(&c_aud, aud_src).unwrap();
    let aud_so = d.join("libaud_tr.so");
    let st = Command::new("cc")
        .args(["-O1", "-fno-stack-protector", "-fcf-protection=none", "-nostdlib", "-fPIC", "-shared", "-Wl,--no-as-needed"])
        .arg(&c_aud)
        .arg(&tc.libc)
        .args(["-lgcc", "-o"])
        .arg(&aud_so)
        .output()
        .unwrap();
    assert!(st.status.success(), "cc aud_tr failed: {st:?}");

    let prog_src = r#"
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int main(void) {
    // 1. 8-byte text relocation redirect (must not SIGSEGV on read-execute .text).
    void *h64 = dlopen("./libtr64.so", RTLD_NOW);
    if (!h64) { fprintf(stderr, "tr64 fail: %s\n", dlerror()); return 2; }
    int (*c64)(void) = (int (*)(void))dlsym(h64, "call_tr_64");
    if (!c64 || c64() != 91) return 3;
    dlclose(h64);

    // 2. 4-byte R_X86_64_PC32 in-range redirect (+32 bytes).
    setenv("TR32_MODE", "inrange", 1);
    void *h32 = dlopen("./libtr32.so", RTLD_NOW);
    if (!h32) { fprintf(stderr, "tr32 inrange fail: %s\n", dlerror()); return 4; }
    int (*rd)(void) = (int (*)(void))dlsym(h32, "read_pc32_disp");
    long (*db)(void) = (long (*)(void))dlsym(h32, "pc32_delta_base");
    if (!rd || !db || (long)rd() != db() + 32) return 5;
    dlclose(h32);

    // 3. 4-byte R_X86_64_PC32 >2 GiB overflow redirect must fail dlopen with overflow text.
    setenv("TR32_MODE", "overflow", 1);
    void *hov = dlopen("./libtr32.so", RTLD_NOW);
    if (hov != NULL) return 6;
    const char *err = dlerror();
    if (!err || !strstr(err, "does not fit its field")) {
        fprintf(stderr, "unexpected overflow err: %s\n", err ? err : "(null)");
        return 7;
    }
    puts("textrel:all:ok");
    return 0;
}
"#;
    let prog = cc_libc_prog(&tc, &d, "prog_tr", prog_src, &[]);
    let lp = format!("{}:{}", d.display(), tc.niji.display());
    let o = run_in(&d, &prog, &[("LD_LIBRARY_PATH", &lp), ("LD_AUDIT", "./libaud_tr.so")], &[]);
    assert_eq!(o.status.code(), Some(0), "textrel audit: {o:?}");
    assert_eq!(stdout_str(&o), "textrel:all:ok\n");
}

/// s27_2_c_0: `la_symbind64` receives full untruncated symbol names well over 128 and 256 bytes
/// across eager `dlopen`, lazy PLT binding, Pass 2 IFUNC resolution, and `dlsym`.
#[test]
fn ld_audit_long_symbol_names_not_truncated() {
    let Some(tc) = toolchain(true) else { return };
    let s = Scratch::dir_in(&target(), "ld-audit-longsym");
    let d = s.to_path_buf();
    let lflag = format!("-L{}", d.display());

    let pfx140 = "long_mangled_prefix_".repeat(7); // 140 bytes (past the old 128-byte cap)
    let pfx260 = "very_long_mangled_name_segment_".repeat(9); // 279 bytes (past audit.rs's 256-byte stack copy)
    let sym_eager = format!("{pfx140}eager_target_suffix_end");
    let sym_lazy = format!("{pfx140}lazy_target_suffix_end");
    let sym_ifunc = format!("{pfx140}ifunc_target_suffix_end");
    let sym_huge = format!("{pfx260}huge_dso_target_suffix_end");

    let def_src = format!(
        r#"
int {sym_eager}(void) {{ return 1; }}
int {sym_lazy}(void) {{ return 2; }}
static int ifunc_real(void) {{ return 3; }}
static void *ifunc_pick(void) {{ return (void *)ifunc_real; }}
int {sym_ifunc}(void) __attribute__((ifunc("ifunc_pick")));
int {sym_huge}(void) {{ return 4; }}
"#
    );
    cc_nostdlib(&d, "liblongdef.so", &def_src, &["-fPIC", "-shared", "-Wl,-soname,liblongdef.so"]);

    // Plugin loaded via dlopen(RTLD_NOW) referencing eager, IFUNC, and >260-byte symbols.
    let plug_src = format!(
        r#"
extern int {sym_eager}(void);
extern int {sym_ifunc}(void);
extern int {sym_huge}(void);
int (*eager_p)(void) = {sym_eager};
int (*ifunc_p)(void) = {sym_ifunc};
int (*huge_p)(void) = {sym_huge};
int run_plug(void) {{ return eager_p() * 10000 + ifunc_p() * 100 + huge_p(); }}
"#
    );
    cc_nostdlib(
        &d,
        "liblongplug.so",
        &plug_src,
        &["-fPIC", "-shared", "-Wl,-z,now", "-Wl,-soname,liblongplug.so", "-Wl,--no-as-needed", &lflag, "-llongdef"],
    );

    let aud_src = format!(
        r#"{AUDIT_RT}
static int alt_eager(void) {{ return 11; }}
static int alt_lazy(void) {{ return 22; }}
static int alt_ifunc(void) {{ return 33; }}
static int alt_huge(void) {{ return 44; }}
unsigned int la_version(unsigned int v) {{ return v; }}
unsigned int la_objopen(struct link_map_t *map, long lmid, unsigned long *cookie) {{
    (void)map; (void)lmid;
    *cookie = 1;
    return LA_FLG_BINDTO | LA_FLG_BINDFROM;
}}
unsigned long la_symbind64(Elf64_Sym_t *sym, unsigned int ndx, unsigned long *refcook,
                           unsigned long *defcook, unsigned int *flags, const char *symname) {{
    (void)ndx; (void)refcook; (void)defcook; (void)flags;
    if (seq(symname, "{sym_eager}")) return (unsigned long)&alt_eager;
    if (seq(symname, "{sym_lazy}")) return (unsigned long)&alt_lazy;
    if (seq(symname, "{sym_ifunc}")) return (unsigned long)&alt_ifunc;
    if (seq(symname, "{sym_huge}")) return (unsigned long)&alt_huge;
    return sym->st_value;
}}
"#
    );
    cc_nostdlib(&d, "libaud_long.so", &aud_src, &["-fPIC", "-shared"]);

    let prog_src = format!(
        r#"
#include <dlfcn.h>
#include <stdio.h>
extern int {sym_lazy}(void);
int main(void) {{
    int lv = {sym_lazy}();
    void *h = dlopen("./liblongplug.so", RTLD_NOW);
    if (!h) {{ fprintf(stderr, "dlopen failed: %s\n", dlerror()); return 2; }}
    int (*rp)(void) = (int (*)(void))dlsym(h, "run_plug");
    if (!rp) return 3;
    int pv = rp();
    int (*ds)(void) = (int (*)(void))dlsym(RTLD_DEFAULT, "{sym_huge}");
    int dv = ds ? ds() : -1;
    dlclose(h);
    printf("lazy=%d plug=%d dlsym=%d\n", lv, pv, dv);
    return (lv == 22 && pv == 113344 && dv == 44) ? 0 : 4;
}}
"#
    );
    let prog = cc_libc_prog(
        &tc,
        &d,
        "prog_long",
        &prog_src,
        &["-Wl,-z,lazy", "-Wl,--no-as-needed", &lflag, "-llongdef"],
    );
    let lp = format!("{}:{}", d.display(), tc.niji.display());
    let o = run_in(&d, &prog, &[("LD_LIBRARY_PATH", &lp), ("LD_AUDIT", "./libaud_long.so")], &[]);
    assert_eq!(o.status.code(), Some(0), "long symbols: {o:?}");
    assert_eq!(stdout_str(&o), "lazy=22 plug=113344 dlsym=44\n");
}
