//! `ld.so` loads and enters a program (phase 14 DL-6, plan/ph14/design.md §1 steps 3 to 5, D-27.14):
//! the start decisions as pure logic (malformed auxiliary vectors refused, the `LD_*` settings, the
//! auxiliary-vector rewrite), the CPU-feature seam, and the built product running a `-nostdlib` PIE
//! with no dependencies 100 times each way (named in `PT_INTERP`, and as `ld.so PROGRAM ARGS`), half
//! with address randomisation off, plus a secure-mode (set-group-ID) child whose environment has
//! lost every `UNSECURE` name before the loader read any `LD_*` name, and a start whose pinned
//! `libc.so.6` is another C library (the diagnostic that names it).
//!
//! no spec clause: plan/ph14/design.md §1, spec/security/threat-model.md "Who clears, and when"
//! (owner approval #2661), phase 14 DL-6 (D-27.14).
//! Skips (with the reason) when `cc` is absent, the product is not built, or (secure test only) the
//! user has no supplementary group or the file system ignores the set-group-ID bit, and (foreign C library
//! test only) when the host's `libc.so.6` needs no version of the loader.
// ARCH(x86_64): the test program is x86-64 assembly and system call numbers; the product is x86_64's.
#![cfg(target_arch = "x86_64")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, missing_docs)]

#[path = "../../core/tests/support/scratch.rs"]
mod scratch;
use scratch::Scratch;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use niji_kernel::auxv::Auxv;
use niji_ld::arch::{Arch, Native};
use niji_ld::start::{self, StartError};

/// The names a secure process must not see (spec/security/threat-model.md, the table: ld.so(8) and
/// the probe), written out here so a name dropped from `rt::start::UNSECURE` is caught.
const UNSECURE: [&str; 34] = [
    "GCONV_PATH", "GETCONF_DIR", "GLIBC_TUNABLES", "HOSTALIASES", "LD_AUDIT", "LD_BIND_NOT", "LD_BIND_NOW", "LD_DEBUG",
    "LD_DEBUG_OUTPUT", "LD_DYNAMIC_WEAK", "LD_HWCAP_MASK", "LD_LIBRARY_PATH", "LD_ORIGIN_PATH", "LD_PRELOAD", "LD_PROFILE",
    "LD_SHOW_AUXV", "LD_VERBOSE", "LD_WARN", "LOCALDOMAIN", "LOCPATH", "MALLOC_ARENA_MAX", "MALLOC_ARENA_TEST",
    "MALLOC_MMAP_MAX_", "MALLOC_MMAP_THRESHOLD_", "MALLOC_PERTURB_", "MALLOC_TOP_PAD_", "MALLOC_TRACE",
    "MALLOC_TRIM_THRESHOLD_", "NIS_PATH", "NLSPATH", "RESOLV_HOST_CONF", "RES_OPTIONS", "TMPDIR", "TZDIR",
];

/// The test program: prints `auxv:ok|bad` (the words after the environment's terminator are an auxiliary
/// vector: every type below 64), `secure:<AT_SECURE>`, `reloc:ok` through a pointer the loader relocates,
/// `entry:ok|bad` (AT_ENTRY is its own `_start`), `phdr:ok|bad` (AT_PHDR inside its image), then one
/// line per argument and environment entry; exits 0. No libc, no dependencies.
const PROGRAM: &str = r#"
static long sys3(long n, long a, long b, long c) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c) : "rcx", "r11", "memory");
    return r;
}
static unsigned long len(const char *s) { unsigned long n = 0; while (s[n]) n++; return n; }
static void put(const char *p, const char *s) { sys3(1, 1, (long)p, len(p)); sys3(1, 1, (long)s, len(s)); sys3(1, 1, (long)"\n", 1); }
static const char *volatile ok = "ok"; /* read through memory: a RELATIVE relocation */
extern char _start[], __ehdr_start[], _end[];
void start_c(long *sp) {
    long argc = sp[0];
    char **argv = (char **)(sp + 1), **envp = argv + argc + 1, **e = envp;
    while (*e) e++;
    long *aux = (long *)(e + 1);
    long secure = -1, entry = 0, phdr = 0, keys = 1;
    for (; aux[0]; aux += 2) {
        if ((unsigned long)aux[0] >= 64) keys = 0; /* not an AT_* type: not the vector */
        if (aux[0] == 23) secure = aux[1];
        if (aux[0] == 9) entry = aux[1];
        if (aux[0] == 3) phdr = aux[1];
    }
    put("auxv:", keys ? "ok" : "bad");
    put("secure:", secure == 1 ? "1" : secure == 0 ? "0" : "missing");
    put("reloc:", ok);
    put("entry:", entry == (long)_start ? "ok" : "bad");
    put("phdr:", phdr > (long)__ehdr_start && phdr < (long)_end ? "ok" : "bad");
    for (long i = 0; i < argc; i++) put("arg:", argv[i]);
    for (e = envp; *e; e++) put("env:", *e);
    sys3(231, 0, 0, 0);
}
__asm__(".globl _start\n_start:\n\tmov %rsp, %rdi\n\tand $-16, %rsp\n\tcall start_c\n\thlt\n");
"#;

fn cc_ok() -> bool {
    Command::new("cc").arg("--version").output().is_ok_and(|o| o.status.success())
}

fn target() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

/// The built interpreter, or `None` (with the reason) before `cargo xtask so`.
fn product() -> Option<PathBuf> {
    let p = target().join("niji").join(Native::INTERP);
    if p.exists() {
        return Some(p);
    }
    eprintln!("SKIP: {} not built (run cargo xtask so)", p.display());
    None
}

/// A scratch directory under the target directory (not /tmp: the set-group-ID test needs a file
/// system that honours the bit).
fn dir(name: &str) -> Scratch {
    Scratch::dir_in(&target(), &format!("ldso-run-{name}"))
}

/// Link the test program with `ld` as its interpreter (plus `extra` flags), into `d`.
fn build(d: &Path, ld: &Path, extra: &[&str]) -> PathBuf {
    let c = d.join("prog.c");
    std::fs::write(&c, PROGRAM).unwrap();
    let exe = d.join("prog");
    let o = Command::new("cc")
        .args(["-nostdlib", "-fPIE", "-pie", "-O1", "-fno-stack-protector", "-fcf-protection=none", "-Wl,-z,relro"])
        .args(extra)
        .arg(format!("-Wl,--dynamic-linker={}", ld.display()))
        .arg(&c)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    exe
}

/// Run with a hang guard only (`timeout`; a regression could spin): the output.
fn run(cmd: &mut Command) -> Output {
    cmd.output().unwrap()
}

fn lines(o: &Output) -> Vec<String> {
    String::from_utf8_lossy(&o.stdout).lines().map(str::to_owned).collect()
}

/// The program's own report: started, relocated, and found its entry and headers in the vector.
fn assert_ran(o: &Output, what: &str) -> Vec<String> {
    assert_eq!(o.status.code(), Some(0), "{what}: {o:?}");
    let l = lines(o);
    for want in ["auxv:ok", "reloc:ok", "entry:ok", "phdr:ok"] {
        assert!(l.iter().any(|x| x == want), "{what}: no {want}: {l:?}");
    }
    l
}

fn randomised(i: usize, setarch: bool, prog: &Path) -> Command {
    let mut c = Command::new("timeout");
    c.arg("60");
    if setarch && i.is_multiple_of(2) {
        c.args(["setarch", "-R"]);
    }
    c.arg(prog);
    c
}

fn setarch_ok() -> bool {
    let ok = Command::new("setarch").args(["-R", "true"]).status().is_ok_and(|s| s.success());
    if !ok {
        eprintln!("NOTE: setarch -R unavailable: all 100 starts randomised");
    }
    ok
}

/// (no spec clause: ld.so's start, plan/ph14/design.md §1 steps 3-5, D-27.14.)
#[test]
fn ldso_run_malformed_auxv_refused() {
    let v = |w: &[u64]| start::program(&Auxv::from_words(w));
    // AT_PHDR 3, AT_PHENT 4, AT_PHNUM 5, AT_ENTRY 9.
    assert_eq!(v(&[3, 0x1000, 4, 56, 5, 9, 9, 0x2000]), Ok(start::Program { phdr: 0x1000, phnum: 9, entry: 0x2000 }));
    assert_eq!(v(&[4, 56, 5, 9, 9, 0x2000]), Err(StartError::NoPhdr));
    assert_eq!(v(&[3, 0, 5, 9, 9, 0x2000]), Err(StartError::NoPhdr));
    assert_eq!(v(&[3, 0x1000, 5, 9]), Err(StartError::NoEntry));
    assert_eq!(v(&[3, 0x1000, 4, 32, 5, 9, 9, 0x2000]), Err(StartError::BadPhent));
    assert_eq!(v(&[3, 0x1000, 9, 0x2000]), Err(StartError::BadPhnum));
    for n in [0, start::PN_XNUM, u64::MAX] {
        assert_eq!(v(&[3, 0x1000, 5, n, 9, 0x2000]), Err(StartError::BadPhnum), "{n}");
    }
    assert!(!start::secure(&Auxv::from_words(&[])));
    assert!(!start::secure(&Auxv::from_words(&[23, 0])));
    assert!(start::secure(&Auxv::from_words(&[23, 1])));
}

/// (no spec clause: ld.so's start, plan/ph14/design.md §1 steps 3-5, D-27.14.)
#[test]
fn ldso_run_aux_rewrite_and_env() {
    let mut w = [3, 1, 4, 99, 5, 2, 7, 0, 9, 3, 6, 4096, 0, 0, 9, 7];
    start::rewrite(&mut w, &start::Program { phdr: 0x10, phnum: 11, entry: 0x20 }, 0x30);
    assert_eq!(w, [3, 0x10, 4, 56, 5, 11, 7, 0x30, 9, 0x20, 6, 4096, 0, 0, 9, 7]);
    let env: [&[u8]; 6] = [b"LD_PRELOADX=a", b"LD_PRELOAD=a  b:c", b"LD_PRELOAD=second", b"LD_BIND_NOW=", b"GLIBC_TUNABLES=x=1", b"LD_LIBRARY_PATH=/l"];
    let ld = start::ld_env(env);
    assert_eq!(ld.preload, Some(&b"a  b:c"[..]));
    assert_eq!(start::preload_names(ld.preload.unwrap()).collect::<Vec<_>>(), [&b"a"[..], b"b", b"c"]);
    assert!(!ld.bind_now);
    assert!(!ld.bind_not);
    assert!(start::ld_env([&b"LD_BIND_NOW=1"[..]]).bind_now);
    assert!(!start::ld_env([&b"LD_BIND_NOT="[..]]).bind_not);
    assert!(start::ld_env([&b"LD_BIND_NOT=1"[..]]).bind_not);
    assert!(!start::ld_env([&b"LD_BIND_NOT="[..], &b"LD_BIND_NOT=1"[..]]).bind_not);
    assert_eq!((ld.tunables, ld.library_path), (Some(&b"x=1"[..]), Some(&b"/l"[..])));
    // The preload file (DL-LD-PRELOAD probe): space, tab, newline and colon separate; `#` comments
    // to the end of its line, also glued to a name; comma and CR are part of a name.
    let file = b"# a.so\nb.so\tc.so::d.so#e.so\n\n f,g.so\rh.so#\ni.so";
    assert_eq!(start::preload_file_names(file).collect::<Vec<_>>(), [&b"b.so"[..], b"c.so", b"d.so", b"f,g.so\rh.so", b"i.so"]);
    assert_eq!(start::preload_names(b"a\tb c\n").collect::<Vec<_>>(), [&b"a\tb"[..], b"c\n"]);
    // Threat model rule 1: a secure process takes an LD_PRELOAD name only without `/`, only from a
    // trusted directory and only set-user-ID; the preload file's names as given.
    use start::PreloadRule::{Search, Skip, TrustedSetUid};
    let rules = [(&b"a.so"[..], true, true, TrustedSetUid), (b"/l/a.so", true, true, Skip), (b"/l/a.so", false, true, Search), (b"a.so", false, true, Search), (b"/l/a.so", true, false, Search), (b"a.so", true, false, Search)];
    for (name, env, secure, want) in rules {
        assert_eq!(start::preload_rule(name, env, secure), want, "{}", String::from_utf8_lossy(name));
    }
    assert!(start::preload_mode_admits(0o104_755) && start::preload_mode_admits(0o4000));
    assert!(!start::preload_mode_admits(0o102_755) && !start::preload_mode_admits(0o100_755) && !start::preload_mode_admits(0o1777));
    assert_eq!(start::preload_ignored(b"n", b"/etc/ld.so.preload", b"r").concat(), b"ERROR: ld.so: object 'n' from /etc/ld.so.preload cannot be preloaded (r): ignored.\n");
    // No spec clause (a libniji diagnostic): a version of the loader missing for a pinned soname
    // means the pinned file is another C library's; any other requirer or provider is the plain
    // version error.
    let ld = Native::INTERP.as_bytes();
    assert!(start::foreign_pinned::<Native>(Some(b"libc.so.6"), ld) && start::foreign_pinned::<Native>(Some(b"libm.so.6"), ld));
    assert!(!start::foreign_pinned::<Native>(Some(b"libfoo.so.1"), ld), "a library that is not pinned");
    assert!(!start::foreign_pinned::<Native>(None, ld), "a requirer without DT_SONAME");
    assert!(!start::foreign_pinned::<Native>(Some(b"libc.so.6"), b"libm.so.6"), "a provider that is not the loader");
    let report = start::foreign_pinned_report(b"/l/libc.so.6", ld, b"GLIBC_PRIVATE", b"/p/lib").concat();
    let want = format!("/l/libc.so.6: not libniji's C library (it needs version `GLIBC_PRIVATE' of {}); this loader takes its own libraries from /p/lib: to run a loader not installed there, set LD_LIBRARY_PATH to the loader's directory\n", Native::INTERP);
    assert_eq!(String::from_utf8_lossy(&report), want);
    assert!(start::needs_objects(&[0x6ffffef5, 0, 1, 7, 0, 0]));
    assert!(!start::needs_objects(&[5, 0, 0, 0, 1, 7]));
}

/// The CPU-feature seam (design §0a item 5): outside `niji_ld::arch`, no loader source executes
/// CPUID or reads `AT_HWCAP*`/`AT_PLATFORM`, and the loader's start takes features from
/// `Native::features`.
/// (no spec clause: ld.so's start, plan/ph14/design.md §1 steps 3-5, D-27.14.)
#[test]
fn ldso_run_features_only_from_arch() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let src = root.join("src");
    // Every file under src/, module directories (src/cache/) included; only the seam itself is exempt.
    let (mut files, mut dirs) = (Vec::new(), vec![src.clone()]);
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                dirs.push(p);
            } else if p != src.join("arch.rs") {
                files.push(p);
            }
        }
    }
    assert!(files.iter().any(|p| p.starts_with(src.join("cache"))), "the walk does not reach src/cache/");
    files.sort(); // FS-ORDER: every file is checked; sorted for a stable first failure
    // The boundary's loader: ld.rs and every file of its modules under ld/ (LD-SPLIT).
    let boundary = root.join("../boundary/src");
    let (mut ld_files, mut ld_dirs) = (vec![boundary.join("ld.rs")], vec![boundary.join("ld")]);
    while let Some(d) = ld_dirs.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                ld_dirs.push(p);
            } else {
                ld_files.push(p);
            }
        }
    }
    ld_files.sort(); // FS-ORDER: as above
    files.extend(ld_files);
    for f in &files {
        let s = std::fs::read_to_string(f).unwrap();
        for bad in ["Features::detect", "cpuid", "AT_HWCAP", "AT_PLATFORM", "xcr0"] {
            assert!(!s.contains(bad), "{}: `{bad}` outside the arch seam", f.display());
        }
    }
    // The loader's start: ld.rs, or ld/entry.rs once the start moved there.
    let start: String = ["ld.rs", "ld/entry.rs"].iter().filter_map(|f| std::fs::read_to_string(boundary.join(f)).ok()).collect();
    assert!(start.contains("Native::features("), "the loader's start (ld.rs, ld/entry.rs) takes no features from the seam");
}

/// (no spec clause: ld.so's start, plan/ph14/design.md §1 steps 3-5, D-27.14.)
#[test]
fn ldso_run_by_interp_at_random_bases() {
    let (Some(ld), true) = (product(), cc_ok()) else { return eprintln!("SKIP: no product or no cc") };
    let d = dir("interp");
    let prog = build(&d, &ld, &[]);
    let setarch = setarch_ok();
    for i in 0..100 {
        let o = run(randomised(i, setarch, &prog).env("NIJI_KEEP", "1").args(["one", "two"]));
        let l = assert_ran(&o, &format!("start {i}"));
        let args: Vec<_> = l.iter().filter(|x| x.starts_with("arg:")).cloned().collect();
        assert_eq!(args, [format!("arg:{}", prog.display()), "arg:one".into(), "arg:two".into()], "start {i}");
        assert!(l.iter().any(|x| x == "env:NIJI_KEEP=1") && l.iter().any(|x| x == "secure:0"), "start {i}: {l:?}");
    }
}

/// (no spec clause: ld.so's start, plan/ph14/design.md §1 steps 3-5, D-27.14.)
#[test]
fn ldso_run_as_program_at_random_bases() {
    let (Some(ld), true) = (product(), cc_ok()) else { return eprintln!("SKIP: no product or no cc") };
    let d = dir("program");
    let prog = build(&d, &ld, &[]);
    let setarch = setarch_ok();
    for i in 0..100 {
        let mut c = randomised(i, setarch, &ld);
        let o = run(c.arg(&prog).arg("x"));
        let l = assert_ran(&o, &format!("start {i}"));
        let args: Vec<_> = l.iter().filter(|x| x.starts_with("arg:")).cloned().collect();
        assert_eq!(args, [format!("arg:{}", prog.display()), "arg:x".into()], "start {i}");
    }
    // Refused without a crash: not an ELF file, a program with a dependency, a missing file.
    let needs = d.join("needs");
    let o = Command::new("cc").args(["-fPIE", "-pie", "-O1"]).arg(d.join("prog.c")).args(["-nostartfiles", "-Wl,--no-as-needed", "-lm", "-o"]).arg(&needs).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    for (arg, msg) in [(d.join("prog.c"), "invalid ELF header"), (needs, "cannot open shared object file"), (d.join("absent"), "cannot open")] {
        let o = run(Command::new(&ld).arg(&arg));
        assert_eq!(o.status.code(), Some(127), "{}: {o:?}", arg.display());
        assert!(String::from_utf8_lossy(&o.stderr).contains(msg), "{}: {o:?}", arg.display());
    }
}

/// A non-secure start reads `LD_PRELOAD` (each name it cannot load gets the reference's "cannot be
/// preloaded" line, DL-LD-PRELOAD probe) and parses the tunables; the program still runs.
/// (no spec clause: ld.so's start, plan/ph14/design.md §1 steps 3-5, D-27.14.)
#[test]
fn ldso_run_reads_ld_settings() {
    let (Some(ld), true) = (product(), cc_ok()) else { return eprintln!("SKIP: no product or no cc") };
    let d = dir("settings");
    let prog = build(&d, &ld, &[]);
    let o = run(Command::new(&prog).env("LD_PRELOAD", "liba.so:libb.so").env("GLIBC_TUNABLES", "glibc.malloc.perturb=1"));
    assert_ran(&o, "settings");
    let err = String::from_utf8_lossy(&o.stderr);
    for n in ["liba.so", "libb.so"] {
        assert!(err.contains(&format!("ERROR: ld.so: object '{n}' from LD_PRELOAD cannot be preloaded (cannot open shared object file): ignored.\n")), "{err}");
    }
}

/// A start whose pinned `libc.so.6` is another C library (here `LD_LIBRARY_PATH` names a directory
/// holding the host's `libc.so.6`, which needs versions of the loader) fails with status 1 and the
/// diagnostic that names the file as not libniji's, the loader's own directory and `LD_LIBRARY_PATH`,
/// in place of the plain version error. Skips when the host's `libc.so.6` needs no version of the
/// loader (it is not another C library).
/// (no spec clause: a libniji diagnostic; the pin is threat model rule 9, D-27.16.)
#[test]
fn ldso_run_foreign_pinned_libc_named() {
    let (Some(ld), true) = (product(), cc_ok()) else { return eprintln!("SKIP: no product or no cc") };
    let host = Command::new("cc").arg("-print-file-name=libc.so.6").output().unwrap();
    let host = PathBuf::from(String::from_utf8_lossy(&host.stdout).trim());
    let Ok(v) = Command::new("readelf").args(["-V", "--wide"]).arg(&host).output() else { return eprintln!("SKIP: no readelf") };
    let needs = String::from_utf8_lossy(&v.stdout);
    let mut file = "";
    let needs_loader = needs.lines().map(str::trim).any(|l| {
        if let Some(f) = l.split("File: ").nth(1) {
            file = f.split_whitespace().next().unwrap_or("");
        }
        file == Native::INTERP && l.contains("Name: GLIBC_")
    });
    if !host.is_absolute() || !needs_loader {
        return eprintln!("SKIP: {} needs no version of the loader (not another C library)", host.display());
    }
    let d = dir("foreign-libc");
    let libs = d.join("libs");
    std::fs::create_dir(&libs).unwrap();
    std::fs::copy(&host, libs.join("libc.so.6")).unwrap();
    std::fs::write(d.join("prog.c"), PROGRAM).unwrap();
    let prog = d.join("prog");
    let o = Command::new("cc")
        .args(["-fPIE", "-pie", "-O1", "-fno-stack-protector", "-nostartfiles", "-Wl,--no-as-needed", "-lc"])
        .arg(format!("-Wl,--dynamic-linker={}", ld.display()))
        .arg(d.join("prog.c"))
        .arg("-o")
        .arg(&prog)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let o = run(Command::new("timeout").arg("60").arg(&prog).env("LD_LIBRARY_PATH", &libs));
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    let err = String::from_utf8_lossy(&o.stderr);
    let head = format!("ld.so: {}: not libniji's C library (it needs version `GLIBC_", libs.join("libc.so.6").display());
    assert!(err.starts_with(&head), "{err}");
    let tail = "; this loader takes its own libraries from /";
    assert!(err.contains(&format!("' of {}){tail}", Native::INTERP)), "{err}");
    assert!(err.ends_with(": to run a loader not installed there, set LD_LIBRARY_PATH to the loader's directory\n"), "{err}");
    assert!(!err.contains("not found (required by"), "the plain version error: {err}");
}

/// R14-18: a set-group-ID program (the kernel sets AT_SECURE; a supplementary group of the user, no
/// root) started through `ld.so` sees none of the UNSECURE names, keeps everything else (near
/// misses included), and the loader read no `LD_*` name before clearing other than `LD_PRELOAD`, the
/// threat model's exception: its bare name `x` is looked for in the trusted directories only (the
/// reference's one line for it, spec/behaviour/dynlink-secure.md).
/// (no spec clause: ld.so's start, plan/ph14/design.md §1 steps 3-5, D-27.14.)
#[test]
fn ldso_run_secure_child_sees_unsecure_cleared() {
    let (Some(ld), true) = (product(), cc_ok()) else { return eprintln!("SKIP: no product or no cc") };
    let id = |a: &str| String::from_utf8(Command::new("id").arg(a).output().unwrap().stdout).unwrap();
    let primary = id("-g").trim().to_owned();
    let Some(group) = id("-G").split_whitespace().find(|g| *g != primary).map(str::to_owned) else {
        return eprintln!("SKIP: the user has no supplementary group (a set-group-ID file needs one without root)");
    };
    let d = dir("secure");
    let prog = build(&d, &ld, &[]);
    assert!(Command::new("chgrp").arg(&group).arg(&prog).status().unwrap().success());
    assert!(Command::new("chmod").arg("g+s").arg(&prog).status().unwrap().success());
    let mut c = Command::new(&prog);
    c.env_clear();
    for n in UNSECURE {
        c.env(n, "x");
    }
    let keep = ["LD_", "LD_LIBRARY_PATH_X", "TMPDIRX", "PATH", "LANG", "MALLOC_CHECK_X"];
    for n in keep {
        c.env(n, "kept");
    }
    let o = run(&mut c);
    let l = assert_ran(&o, "secure");
    if l.iter().any(|x| x == "secure:0") {
        return eprintln!("SKIP: the kernel did not set AT_SECURE (the file system ignores set-group-ID here)");
    }
    assert!(l.iter().any(|x| x == "secure:1"), "{l:?}");
    // Threat model rule 11: a secure process ignores LD_TRACE_LOADED_OBJECTS and runs normally.
    let traced = run(c.env("LD_TRACE_LOADED_OBJECTS", "1"));
    let t = assert_ran(&traced, "secure, traced");
    assert!(!t.iter().any(|x| x.contains(" => ") || x.contains("linux-vdso")), "secure: LD_TRACE_LOADED_OBJECTS listed: {t:?}");
    let env: Vec<&str> = l.iter().filter_map(|x| x.strip_prefix("env:")).collect();
    for n in UNSECURE {
        assert!(!env.iter().any(|e| e.split('=').next() == Some(n)), "{n} reached the secure program: {env:?}");
    }
    for n in keep {
        assert!(env.contains(&format!("{n}=kept").as_str()), "{n} was removed: {env:?}");
    }
    assert_eq!(
        String::from_utf8_lossy(&o.stderr),
        "ERROR: ld.so: object 'x' from LD_PRELOAD cannot be preloaded (cannot open shared object file): ignored.\n",
        "the loader read an LD_* name other than LD_PRELOAD before clearing"
    );
}
