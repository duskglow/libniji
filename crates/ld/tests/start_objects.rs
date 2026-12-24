//! No fixed limit on the objects `ld.so` loads at program start (DL-STARTUP-OBJECTS, GitHub issue
//! #9; ld.so(8): the program's dependencies are loaded "recursively", with no count stated): a
//! program linked against `N` trivial libraries, `N` past every bound the loader once had (64
//! objects, 128 inline dependency links, 255 as an 8-bit index, 256 objects in a `--list`), starts,
//! runs every constructor and destructor once (the exit in the reverse of the start's order), sees
//! every object through `dl_iterate_phdr`, can `dlopen` more (the loader's records of the start-time
//! objects then cost less than a page each), and is listed whole by `--list`; under
//! address-space limits the start either runs or ends with the loader's message and status 127,
//! never a signal.
//!
//! Skips (with the reason) when `cc` is absent or the products are not built.
// ARCH(x86_64): the corpus is built with the host compiler for x86_64 and run under the x86_64 loader.
#![cfg(target_arch = "x86_64")]
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, clippy::expect_used, clippy::panic)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use niji_ld::arch::{Arch, Native};
use niji_ld::elf::Elf;
use niji_ld::shstk::{marked, start_allowed};

/// Libraries the program needs: past 64, 128, 255 and 256.
const N: usize = 300;

fn target() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

/// The command that builds `out` from `src` with `flags` in `d`.
fn cc(d: &Path, out: &str, src: &str, flags: &[&str]) -> Command {
    let c = d.join(format!("{out}.c"));
    std::fs::write(&c, src).unwrap();
    let mut cmd = Command::new("cc");
    cmd.args(["-O1", "-fno-builtin", "-fno-stack-protector", "-fcf-protection=none"]).arg(&c).args(flags).arg("-o").arg(d.join(out));
    cmd
}

fn built(mut cmd: Command, what: &str) {
    let r = cmd.output().unwrap();
    assert!(r.status.success(), "{what}: {}", String::from_utf8_lossy(&r.stderr));
}

/// `libl<k>.so`: `f<k>` returns `k` (`fx`: 120); its constructor writes `c<k>`, its destructor `d<k>`.
fn lib_src(k: &str) -> String {
    let v = if k == "x" { "120" } else { k };
    let line = |p: &str| format!("write(1, \"{p}{k}\\n\", {})", k.len() + 2);
    format!("#include <unistd.h>\n__attribute__((constructor)) static void c(void) {{ {}; }}\n__attribute__((destructor)) static void d(void) {{ {}; }}\nint f{k}(void) {{ return {v}; }}\n", line("c"), line("d"))
}

/// The program: the sum of every `f<k>`, the objects `dl_iterate_phdr` reports, `dlsym`
/// lookups against `RTLD_DEFAULT` past 64 start objects before any `dlopen`, `fx` of `libx.so`
/// opened with `dlopen` (plus `dladdr` and `dlclose`), and the process's anonymous kilobytes
/// (`/proc/self/smaps_rollup`, proc(5)) before `dlsym`, after `dlsym`, and after `dlopen`.
fn prog_src() -> String {
    let mut s = String::from(
        "#define _GNU_SOURCE\n#include <dlfcn.h>\n#include <fcntl.h>\n#include <link.h>\n\
         #include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n#include <unistd.h>\n",
    );
    s.push_str(
        "static long anon_kb(void) {\n    char b[4096];\n    \
         int fd = open(\"/proc/self/smaps_rollup\", O_RDONLY);\n    if (fd < 0) return -1;\n    \
         long n = read(fd, b, sizeof b - 1);\n    close(fd);\n    if (n <= 0) return -1;\n    \
         b[n] = 0;\n    char *p = strstr(b, \"\\nAnonymous:\");\n    \
         return p ? strtol(p + 11, 0, 10) : -1;\n}\n",
    );
    s.push_str(
        "static int check_addr(void *p, const char *so, const char *sym) {\n    Dl_info i;\n    \
         if (!p || !dladdr(p, &i) || !i.dli_fname || !i.dli_sname) return 0;\n    \
         size_t fl = strlen(i.dli_fname), sl = strlen(so);\n    \
         return fl >= sl && strcmp(i.dli_fname + fl - sl, so) == 0 && strcmp(i.dli_sname, sym) == 0;\n}\n",
    );
    for k in 1..=N {
        writeln!(s, "int f{k}(void);").unwrap();
    }
    s.push_str(
        "static int count(struct dl_phdr_info *i, size_t z, void *d) { \
         (void)i; (void)z; ++*(int *)d; return 0; }\nint main(void) {\n    long sum = 0;\n",
    );
    for k in 1..=N {
        writeln!(s, "    sum += f{k}();").unwrap();
    }
    s.push_str(
        "    int n = 0;\n    dl_iterate_phdr(count, &n);\n    long before = anon_kb();\n    \
         int (*d1)(void) = (int (*)(void))dlsym(RTLD_DEFAULT, \"f1\");\n    \
         int (*d70)(void) = (int (*)(void))dlsym(RTLD_DEFAULT, \"f70\");\n    \
         int (*d300)(void) = (int (*)(void))dlsym(RTLD_DEFAULT, \"f300\");\n    \
         void *dld = dlsym(RTLD_DEFAULT, \"_dl_get_tls_static_info\");\n    \
         long after_dlsym = anon_kb();\n    \
         void *h = dlopen(\"libx.so\", RTLD_NOW);\n    \
         int (*fx)(void) = h ? (int (*)(void))dlsym(h, \"fx\") : 0;\n    \
         int aok = check_addr((void *)d70, \"libl70.so\", \"f70\") \
         && check_addr((void *)d300, \"libl300.so\", \"f300\") \
         && check_addr((void *)fx, \"libx.so\", \"fx\");\n    \
         int fxv = fx ? fx() : -1;\n    \
         int closed = h ? dlclose(h) : -1;\n    \
         char b[160];\n    \
         int len = snprintf(b, sizeof b, \
         \"sum=%ld objects=%d x=%d dlsym=%d,%d,%d,%d addr=%d close=%d\\n\", \
         sum, n, fxv, d1 ? d1() : -1, d70 ? d70() : -1, d300 ? d300() : -1, \
         dld != 0, aok, closed);\n    write(1, b, len);\n    \
         long after = anon_kb();\n    \
         len = snprintf(b, sizeof b, \"anon=%ld %ld %ld\\n\", before, after_dlsym, after);\n    \
         write(1, b, len);\n    return 0;\n}\n",
    );
    s
}

/// The corpus in a new scratch directory of its own (`tag`: each test builds its own, as tests run at once): (directory, `ld.so`, program), or `None` with the reason printed.
fn corpus(tag: &str) -> Option<(PathBuf, PathBuf, PathBuf)> {
    if !Command::new("cc").arg("--version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("SKIP: no system C compiler to build the corpus");
        return None;
    }
    let lib = target().join("niji");
    let ld = lib.join(Native::INTERP);
    if !ld.exists() || !lib.join("libc.so.6").exists() || !lib.join("niji-crt1.o").exists() {
        eprintln!("SKIP: ld.so, libc.so.6 or niji-crt1.o not built (run cargo xtask so)");
        return None;
    }
    let d = target().join(format!("ld-start-objects-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let d = std::fs::canonicalize(d).unwrap();
    // libc named by path (its DT_SONAME tag made inert), as the other loader corpora name it.
    let mut so = std::fs::read(lib.join("libc.so.6")).unwrap();
    let elf = Elf::parse::<Native>(&so).unwrap();
    let dynph = elf.find(niji_ld::elf::pt::DYNAMIC).unwrap();
    let (off, len) = (dynph.offset as usize, dynph.filesz as usize);
    let at = (off..off + len).step_by(16).find(|&o| so[o..o + 8] == 14u64.to_le_bytes()).expect("libc.so.6 has a DT_SONAME");
    so[at..at + 8].copy_from_slice(&0x6fff_fdf8u64.to_le_bytes());
    let libc = d.join("libc-dl.so");
    std::fs::write(&libc, &so).unwrap();
    let libc_s = libc.to_str().unwrap();
    let names: Vec<String> = (1..=N).map(|k| k.to_string()).chain(["x".to_string()]).collect();
    for chunk in names.chunks(32) {
        let jobs: Vec<_> = chunk
            .iter()
            .map(|k| {
                let name = if k == "x" { "libx.so".to_string() } else { format!("libl{k}.so") };
                let soname = format!("-Wl,-soname,{name}");
                (name.clone(), cc(&d, &name, &lib_src(k), &["-nostdlib", "-fPIC", "-shared", "-Wl,--no-as-needed", &soname, libc_s]).spawn().unwrap())
            })
            .collect();
        for (name, job) in jobs {
            let r = job.wait_with_output().unwrap();
            assert!(r.status.success(), "{name} did not build");
        }
    }
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let (ldir, rpath) = (format!("-L{}", d.display()), format!("-Wl,-rpath,{}", d.display()));
    let crt1 = lib.join("niji-crt1.o");
    let mut flags: Vec<String> = ["-nostdlib", "-fPIE", "-pie", "-Wl,--no-as-needed", &interp, crt1.to_str().unwrap(), &ldir, &rpath].map(String::from).to_vec();
    flags.extend((1..=N).map(|k| format!("-l:libl{k}.so")));
    flags.extend([libc_s.to_string(), ld.to_str().unwrap().to_string(), "-lgcc".to_string()]);
    let flags: Vec<&str> = flags.iter().map(String::as_str).collect();
    built(cc(&d, "prog", &prog_src(), &flags), "prog");
    let prog = d.join("prog");
    Some((d, ld, prog))
}

/// Run `cmd` with an empty environment (keeping `PATH`) plus `extra_env`.
fn run_with(cmd: &mut Command, extra_env: &[(&str, &str)]) -> Output {
    cmd.env_clear();
    if let Some(p) = std::env::var_os("PATH") {
        cmd.env("PATH", p);
    }
    for &(k, v) in extra_env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

/// Run `cmd` with an empty environment.
fn run(cmd: &mut Command) -> Output {
    run_with(cmd, &[])
}

/// The `<tag><k>` lines of `out` in order, as `k` (the library lines only: `x` left out).
fn seq(out: &str, tag: char) -> Vec<usize> {
    out.lines().filter_map(|l| l.strip_prefix(tag)).filter_map(|k| k.parse().ok()).collect()
}

/// Run `prog` with `extra_env` and verify constructors, destructors, symbol lookup, and memory growth.
fn check_prog_run(prog: &Path, extra_env: &[(&str, &str)], label: &str) {
    let o = run_with(&mut Command::new(prog), extra_env);
    let out = String::from_utf8_lossy(&o.stdout);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "a start of {N} libraries ({label}) failed: {:?}\n{err}", o.status);
    let ctors = seq(&out, 'c');
    let mut sorted = ctors.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, (1..=N).collect::<Vec<_>>(), "every constructor runs once ({label})");
    let mut dtors = seq(&out, 'd');
    dtors.reverse();
    assert_eq!(dtors, ctors, "the destructors run once each, in the reverse of the constructors' order ({label})");
    assert_eq!(out.lines().filter(|l| *l == "cx" || *l == "dx").count(), 2, "the dlopened library's constructor and destructor run once ({label})\n{out}");
    let line = out.lines().find(|l| l.starts_with("sum=")).unwrap_or_default();
    let fields: Vec<&str> = line.split([' ', '=']).collect();
    assert_eq!(fields.get(1), Some(&(N * (N + 1) / 2).to_string().as_str()), "every library's function is bound ({label}): {line}");
    let seen: usize = fields.get(3).and_then(|v| v.parse().ok()).unwrap_or(0);
    assert!(seen > N + 2, "dl_iterate_phdr reports the program, its {N} libraries, libc and ld.so ({label}): {line}");
    assert_eq!(fields.get(5), Some(&"120"), "dlopen after a start of {N} objects works ({label}): {line}");
    assert_eq!(fields.get(7), Some(&"1,70,300,1"), "dlsym(RTLD_DEFAULT) past 64 objects works ({label}): {line}");
    assert_eq!(fields.get(9), Some(&"1"), "dladdr past 64 start objects matches filename and symbol ({label}): {line}");
    assert_eq!(fields.get(11), Some(&"0"), "dlclose after adopting >64 start objects succeeds ({label}): {line}");
    // no spec clause (loader footprint, D-27.113 and D-27.124): kept start-time records stay live
    // past 64 objects so `dlsym(RTLD_DEFAULT)` adopts them without allocating `Loader` or
    // re-reading images (< 0.5 KiB per start object), and the first `dlopen` stays well under two
    // pages per start-time object.
    let line = out.lines().find(|l| l.starts_with("anon=")).unwrap_or_default();
    let kb: Vec<i64> = line.trim_start_matches("anon=").split(' ').filter_map(|v| v.parse().ok()).collect();
    let (Some(&before), Some(&after_dlsym), Some(&after)) = (kb.first(), kb.get(1), kb.get(2)) else {
        panic!("no anonymous memory sizes ({label}): {line:?}\n{out}");
    };
    eprintln!("anonymous ({label}): start {before} kB -> dlsym {after_dlsym} kB -> dlopen {after} kB ({N} objects)");
    if before < 0 || after_dlsym < 0 || after < 0 {
        eprintln!("SKIP footprint ({label}): /proc/self/smaps_rollup not readable");
    } else {
        assert!(
            after_dlsym - before < (N as i64) / 2,
            "dlsym(RTLD_DEFAULT) on {N} start objects grew anonymous memory by {} kB ({label}, expected kept records)",
            after_dlsym - before,
        );
        assert!(
            after - before < (N as i64) * 8,
            "the first dlopen after a start of {N} objects grew the process by {} kB ({label}): \
             two pages or more per start-time object",
            after - before,
        );
    }
}

/// s27_1_c_1_1 (no count of start-time objects is refused): a start of `N` libraries runs whole.
#[test]
fn start_objects_past_every_old_bound() {
    let Some((d, ld, prog)) = corpus("run") else { return };
    // Default lazy PLT binding exercises lazy resolution past 64 start objects.
    check_prog_run(&prog, &[], "lazy");
    // Eager binding (`LD_BIND_NOW=1`) prevents constructors and `anon_kb` from adopting start
    // records via lazy PLT resolution, so `dlsym(RTLD_DEFAULT)` is the first call that adopts them.
    check_prog_run(&prog, &[("LD_BIND_NOW", "1")], "bind-now");
    // `--list`: every library on its own line.
    let o = run(Command::new(&ld).arg("--list").arg(&prog));
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success(), "--list of {N} libraries failed: {}", String::from_utf8_lossy(&o.stderr));
    for k in 1..=N {
        let want = format!("\tlibl{k}.so => {}/libl{k}.so (0x", d.display());
        assert!(out.lines().any(|l| l.starts_with(&want)), "--list leaves out libl{k}.so");
    }
    std::fs::remove_dir_all(&d).ok();
}

/// no spec clause (the loader's tables are allocated, so the only start-time limit is memory): under
/// a sweep of address-space limits, from the first one at which the loader runs at all, the start
/// either runs or ends with one `ld.so:` line and status 127; never a signal. Every limit refused is
/// swept; the sweep ends once two runs in a row complete (a larger limit only adds room no growth
/// path lacks; on the Zen 1 host the full sweep to 48 MiB ran 95 of its 189 limits above that point
/// and none of them was refused).
#[test]
fn start_objects_out_of_memory_is_clean() {
    let Some((d, _, prog)) = corpus("oom") else { return };
    let (mut ran, mut refused, mut in_row, mut first_ran) = (0, 0, 0, None);
    let mut reasons = std::collections::BTreeSet::new();
    for kb in (1024..=48 * 1024).step_by(256) {
        if in_row == 2 {
            break;
        }
        let o = run(Command::new("sh").arg("-c").arg(format!("ulimit -v {kb}; exec \"$0\"")).arg(&prog));
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        let loader = err.starts_with("ld.so:") || err.contains("error while loading shared libraries");
        if ran + refused == 0 && !o.status.success() && !loader {
            continue; // below the kernel's own need: the loader never ran
        }
        if o.status.success() {
            ran += 1;
            in_row += 1;
            first_ran.get_or_insert(kb);
            continue;
        }
        in_row = 0;
        refused += 1;
        assert_eq!(o.status.code(), Some(127), "limit {kb} KiB: not the loader's clean failure: {:?}\n{err}", o.status);
        assert!(loader && err.lines().count() == 1, "limit {kb} KiB: one loader line expected:\n{err}");
        reasons.insert(err.split(": ").last().unwrap_or_default().trim().to_string());
    }
    assert!(ran > 0, "the program never ran within the sweep's largest limit");
    eprintln!("start under limits: {refused} refused ({reasons:?}), {ran} ran, the first at {first_ran:?} KiB");
    std::fs::remove_dir_all(&d).ok();
}

/// Builds `name` from one C function with `flags`, without start files or libraries (the host's
/// own start files would change the AND), or `None` when the compiler is missing or refuses.
fn build_shstk(d: &Path, name: &str, flags: &[&str]) -> Option<Vec<u8>> {
    let src = d.join("f.c");
    std::fs::write(&src, "int f(int x) { return x + 1; }\n").unwrap();
    let out = d.join(name);
    let st = Command::new("cc")
        .args(["-shared", "-fPIC", "-nostdlib", "-O1"])
        .args(flags)
        .arg(&src)
        .arg("-o")
        .arg(&out)
        .output()
        .ok()?;
    if !st.status.success() {
        eprintln!("SKIP: cc {flags:?}: {}", String::from_utf8_lossy(&st.stderr));
        return None;
    }
    Some(std::fs::read(out).unwrap())
}

/// The shadow stack's start-up decision on real objects (D-21.6): `niji_ld::shstk::marked` reads the
/// x86-64 psABI §2.1.7 `GNU_PROPERTY_X86_FEATURE_1_AND` property's SHSTK bit from a shared object the
/// host linker built, and `start_allowed` is the AND over every object of a start, so one unmarked
/// object anywhere in the list (not only the first) keeps the shadow stack off. Needs a C compiler
/// whose linker takes `-z shstk` (else SKIP); no CPU feature is needed.
///
/// Trace: no spec clause (psABI §2.1.7 program property; the start-up rule is D-21.6, probe-settled).
/// A start enables the shadow stack only when every object is marked; an unmarked object in any
/// position of the list vetoes it.
#[test]
fn start_needs_every_object_marked() {
    let d = target().join(format!("ld-shstk-marking-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let Some(m) = build_shstk(&d, "m.so", &["-fcf-protection=full", "-Wl,-z,shstk"]) else { return };
    let Some(u) = build_shstk(&d, "u.so", &["-fcf-protection=none"]) else { return };
    let (m, u) = (Elf::parse::<Native>(&m).unwrap(), Elf::parse::<Native>(&u).unwrap());
    assert!(marked::<Native>(&m), "-z shstk object not seen as marked");
    assert!(!marked::<Native>(&u), "object without the property seen as marked");
    assert!(start_allowed::<Native>([&m, &m, &m].into_iter()), "all marked: start refused");
    for objs in [[&u, &m, &m], [&m, &u, &m], [&m, &m, &u]] {
        assert!(!start_allowed::<Native>(objs.into_iter()), "an unmarked object did not veto the start");
    }
    std::fs::remove_dir_all(&d).unwrap();
}
