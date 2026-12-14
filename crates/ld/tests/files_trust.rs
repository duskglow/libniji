//! The loader's own files under the trust rules (TRUSTED-FILES-DESIGN F1/F2, D-X.254; threat model
//! loader rule 5): `/etc/ld.so.cache` and `/etc/ld.so.preload` are used only when they pass the
//! verdict (a regular file, an owner the process admits, not writable by group or others); a file
//! that fails it is treated as absent (the search starts from the default directories, nothing is
//! preloaded) and makes exactly one record to the system log naming the file and the reason. An
//! empty or missing file is absent and reported never. A cache that fails its parse is reported too.
//!
//! The cases run in a user namespace with overlay mounts on `/etc` and `/usr/lib` (as
//! `exec_stack.rs`). Skips (with the reason) when `cc`, the products, the namespace or the log
//! redirection are not available.
// ARCH(x86_64): the corpus is built with the host compiler for x86_64 and run under the x86_64 loader.
#![cfg(target_arch = "x86_64")]
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "../../core/tests/support/contain.rs"]
mod contain;

use niji_ld::arch::{Arch, Native};

fn target() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

fn cc(d: &Path, out: &str, src: &str, flags: &[&str]) -> PathBuf {
    let c = d.join(format!("{out}.c"));
    std::fs::write(&c, src).unwrap();
    let o = d.join(out);
    let r = Command::new("cc").args(["-O1", "-fno-builtin", "-fno-stack-protector", "-fcf-protection=none"]).arg(&c).args(flags).arg("-o").arg(&o).output().unwrap();
    assert!(r.status.success(), "{out}: {}", String::from_utf8_lossy(&r.stderr));
    o
}

/// The program: prints `hi` and returns `foo()` (its start-up dependency's function).
const PROG: &str = "#include <stdio.h>\nint foo(void);\nint main(void) { puts(\"hi\"); return foo(); }\n";
/// The dependency: found only through the cache (its directory is in no default list).
const FOO: &str = "int foo(void) { return 0; }\n";
/// A library holding a constructor that prints a word: what the preload file names.
/// It writes by the system call (the setup's own utilities load it too) and only in `prog`.
const PRE: &str = "static long w(const void *p, long l) { long r; __asm__ volatile(\"syscall\" : \"=a\"(r) : \"0\"(1L), \"D\"(1L), \"S\"(p), \"d\"(l) : \"rcx\", \"r11\", \"memory\"); return r; }\n__attribute__((constructor)) static void c(int argc, char **argv) { char *a = argc > 0 ? argv[0] : 0; long n = 0; while (a && a[n]) n++; if (n >= 4 && a[n-4] == 'p' && a[n-3] == 'r' && a[n-2] == 'o' && a[n-1] == 'g') w(\"preloaded\\n\", 10); }\n";

struct Corpus {
    d: PathBuf,
    prog: PathBuf,
    ldconfig: PathBuf,
}

fn corpus(name: &str) -> Option<Corpus> {
    if !Command::new("cc").arg("--version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("SKIP: no system C compiler to build the corpus");
        return None;
    }
    let lib = target().join("niji");
    let ld = lib.join(Native::INTERP);
    let ldconfig = lib.join("ldconfig");
    if !ld.exists() || !lib.join("libc.so.6").exists() || !lib.join("niji-crt1.o").exists() || !ldconfig.exists() {
        eprintln!("SKIP: ld.so, libc.so.6, niji-crt1.o or ldconfig not built (run cargo xtask so)");
        return None;
    }
    let d = target().join(format!("ld-files-trust-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let d = std::fs::canonicalize(d).unwrap();
    // libc named by path (its DT_SONAME tag made inert), as the other loader corpora name it.
    let mut so = std::fs::read(lib.join("libc.so.6")).unwrap();
    let elf = niji_ld::elf::Elf::parse::<Native>(&so).unwrap();
    let dynph = elf.find(niji_ld::elf::pt::DYNAMIC).unwrap();
    let (off, len) = (dynph.offset as usize, dynph.filesz as usize);
    let at = (off..off + len).step_by(16).find(|&o| so[o..o + 8] == 14u64.to_le_bytes()).expect("libc.so.6 has a DT_SONAME");
    so[at..at + 8].copy_from_slice(&0x6fff_fdf8u64.to_le_bytes());
    let libc = d.join("libc-dl.so");
    std::fs::write(&libc, &so).unwrap();
    let libc_s = libc.to_str().unwrap().to_owned();
    cc(&d, "libfoo.so", FOO, &["-nostdlib", "-fPIC", "-shared", "-Wl,-soname,libfoo.so.1", &libc_s]);
    cc(&d, "libpre.so", PRE, &["-nostdlib", "-fPIC", "-shared", &libc_s]);
    let flags = [
        "-nostdlib".to_owned(),
        "-fPIE".to_owned(),
        "-pie".to_owned(),
        "-Wl,--no-as-needed".to_owned(),
        format!("-Wl,--dynamic-linker={}", ld.display()),
        lib.join("niji-crt1.o").to_str().unwrap().to_owned(),
        format!("-L{}", d.display()),
        "-lfoo".to_owned(),
        libc_s,
        ld.to_str().unwrap().to_owned(),
        "-lgcc".to_owned(),
    ];
    let prog = cc(&d, "prog", PROG, &flags.iter().map(String::as_str).collect::<Vec<_>>());
    Some(Corpus { d, prog, ldconfig })
}

/// The namespace base: overlays on `/etc` (the cache and the preload file) and a directory
/// `$D/ns/obj` holding the dependency under its soname and the preload library; `/dev/log`
/// bound to the test's datagram socket.
const BASE: &str = r#"set -e
mount -t tmpfs -o mode=0755 t "$D/ns"
mkdir "$D/ns/ue" "$D/ns/we" "$D/ns/obj"
mount -t overlay o -o "lowerdir=/etc,upperdir=$D/ns/ue,workdir=$D/ns/we" /etc
cp "$D/libfoo.so" "$D/ns/obj/libfoo.so.1"
cp "$D/libpre.so" "$D/ns/obj/libpre.so"
chmod 0755 "$D/ns/obj"
t=$(readlink -f /dev/log)
d=$(dirname "$t")
if [ "$d" != /dev ]; then mount -t tmpfs -o mode=0755 t "$d"; touch "$t"; fi
mount --bind "$D/log.sock" "$t""#;

fn ns(c: &Corpus, setup: &str, argv: &[&str]) -> Output {
    std::fs::create_dir_all(c.d.join("ns")).unwrap();
    let script = format!("umask 022\n({BASE}\n) || exit 98\n(set -e\n{setup}\n) || exit 99\nexec \"$@\"\n");
    let o = contain::user_ids("sh").args(["-c", &script, "sh"]).args(argv).env("D", &c.d).output().unwrap();
    assert_ne!(o.status.code(), Some(99), "setup failed: {setup}: {}", String::from_utf8_lossy(&o.stderr));
    o
}

/// A scratch directory, the log socket and the namespace check; `None` with the reason printed.
fn setup(name: &str) -> Option<(Corpus, std::os::unix::net::UnixDatagram)> {
    let c = corpus(name)?;
    if !contain::user_ids("true").output().is_ok_and(|o| o.status.success()) {
        eprintln!("SKIP: no setpriv, or no user namespace with subordinate ids (unshare -r --map-auto)");
        return None;
    }
    let log = std::os::unix::net::UnixDatagram::bind(c.d.join("log.sock")).unwrap();
    log.set_nonblocking(true).unwrap();
    std::fs::set_permissions(c.d.join("log.sock"), std::os::unix::fs::PermissionsExt::from_mode(0o777)).unwrap();
    let r = ns(&c, "", &["true"]);
    if r.status.code() != Some(0) {
        eprintln!("SKIP: no overlay mount or /dev/log redirection in a user namespace: {:?}", r.status.code());
        return None;
    }
    Some((c, log))
}

fn drain(log: &std::os::unix::net::UnixDatagram) -> Vec<String> {
    let mut got = Vec::new();
    let mut b = [0u8; 2048];
    while let Ok(n) = log.recv(&mut b) {
        got.push(String::from_utf8_lossy(&b[..n]).into_owned());
    }
    got
}

/// The shell commands making `/etc/ld.so.cache` (by the built `ldconfig`, listing the directory
/// holding the dependency) owned by root, mode 0644.
fn cache_setup(c: &Corpus) -> String {
    format!("echo \"$D/ns/obj\" > $D/ns/files-trust.conf\n{} -X -f $D/ns/files-trust.conf -C /etc/ld.so.cache\nchown 0:0 /etc/ld.so.cache\nchmod 0644 /etc/ld.so.cache\n", c.ldconfig.display())
}

fn run_prog(c: &Corpus, setup: &str) -> (Option<i32>, String, String) {
    let o = ns(c, setup, &[c.prog.to_str().unwrap()]);
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

/// no spec clause (TRUSTED-FILES-DESIGN F1; threat model loader rule 5). The cache a program finds
/// its dependency through: used when root-owned and not writable by others; ignored (the search
/// then starts from the default directories, where the dependency is not) when it is mode 0666, a
/// FIFO (never waited for), a directory, owned by another user, or fails its parse; each ignored
/// file makes exactly one record naming `/etc/ld.so.cache` and the reason, and an empty or a
/// missing cache makes none.
#[test]
fn cache_is_used_only_when_trusted() {
    let Some((c, log)) = setup("cache") else { return };
    let base = cache_setup(&c);
    let (code, out, err) = run_prog(&c, &base);
    assert_eq!((code, out.as_str()), (Some(0), "hi\n"), "control: {err}");
    assert!(drain(&log).is_empty(), "control: no record");
    for (change, reason) in [
        ("chmod 0666 /etc/ld.so.cache", Some("writable by group or others")),
        ("chmod 0664 /etc/ld.so.cache", Some("writable by group or others")),
        ("chown 1 /etc/ld.so.cache", Some("untrusted owner")),
        ("rm /etc/ld.so.cache; mkfifo /etc/ld.so.cache", Some("not a regular file")),
        ("rm /etc/ld.so.cache; mkdir /etc/ld.so.cache", Some("not a regular file")),
        ("printf 'not a cache, but long enough to pass the size check, no' > /etc/ld.so.cache", Some("malformed")),
        (": > /etc/ld.so.cache", None),
        ("rm /etc/ld.so.cache", None),
    ] {
        let (code, out, err) = run_prog(&c, &format!("{base}{change}\n"));
        assert_eq!((code, out.as_str()), (Some(127), ""), "{change}: the dependency is not found: {err}");
        assert!(err.contains("libfoo.so.1"), "{change}: {err}");
        let got = drain(&log);
        match reason {
            Some(r) => {
                assert_eq!(got.len(), 1, "{change}: one record: {got:?}");
                let want = format!("]: ignored /etc/ld.so.cache ({r})");
                assert!(got[0].starts_with("<82>niji-trust[") && got[0].contains(&want), "{change}: {got:?}");
            }
            None => assert!(got.is_empty(), "{change}: no record: {got:?}"),
        }
    }
    let _ = std::fs::remove_dir_all(&c.d);
}

/// no spec clause (TRUSTED-FILES-DESIGN F1, D-X.254 M1: a secure process admits the root-owned only).
/// A program started set-group-ID (AT_SECURE) with a cache owned by the user it runs as: the cache
/// is ignored, one record, the dependency not found.
#[test]
fn cache_secure_admits_root_only() {
    let Some((c, log)) = setup("secure") else { return };
    let base = cache_setup(&c);
    let prog = c.prog.to_str().unwrap();
    let sgid = format!("{base}chown 0:2 {prog}\nchmod 2755 {prog}\nchown 1 /etc/ld.so.cache\n");
    // Whether a set-group-ID program is secure here (not under no_new_privs or on a nosuid file system).
    let probe = cc(&c.d, "secure", "#include <stdio.h>\n#include <sys/auxv.h>\nint main(void) { printf(\"%lu\\n\", getauxval(AT_SECURE)); return 0; }\n", &[]);
    let probe_s = probe.to_str().unwrap();
    let who = ["setpriv", "--reuid", "1", "--regid", "3", "--clear-groups"];
    let p = ns(&c, &format!("{sgid}chown 0:2 {probe_s}\nchmod 2755 {probe_s}\n"), &[who.as_slice(), &[probe_s]].concat());
    if String::from_utf8_lossy(&p.stdout) != "1\n" {
        eprintln!("SKIP: a set-group-ID program is not secure here (no_new_privs or nosuid): {:?}", String::from_utf8_lossy(&p.stdout));
        let _ = std::fs::remove_dir_all(&c.d);
        return;
    }
    let o = ns(&c, &sgid, &[who.as_slice(), &[prog]].concat());
    assert_eq!(o.status.code(), Some(127), "the dependency is not found: {}", String::from_utf8_lossy(&o.stderr));
    let got = drain(&log);
    assert_eq!(got.len(), 1, "one record: {got:?} {}", String::from_utf8_lossy(&o.stderr));
    assert!(got[0].contains("]: ignored /etc/ld.so.cache (untrusted owner)"), "{got:?}");
    let _ = std::fs::remove_dir_all(&c.d);
}

/// no spec clause (TRUSTED-FILES-DESIGN F2; threat model loader rule 1). The preload file naming
/// a library: preloaded when root-owned and not writable by others; nothing is preloaded, and one
/// record names `/etc/ld.so.preload` and the reason, when it is mode 0666, owned by another user,
/// a FIFO or a directory; empty or missing: nothing preloaded, no record.
#[test]
fn preload_file_is_used_only_when_trusted() {
    let Some((c, log)) = setup("preload") else { return };
    let base = format!("{}echo \"$D/ns/obj/libpre.so\" > /etc/ld.so.preload\nchown 0:0 /etc/ld.so.preload\nchmod 0644 /etc/ld.so.preload\n", cache_setup(&c));
    let (code, out, err) = run_prog(&c, &base);
    assert_eq!((code, out.as_str()), (Some(0), "preloaded\nhi\n"), "control: {err}");
    assert!(drain(&log).is_empty(), "control: no record");
    for (change, reason) in [
        ("chmod 0666 /etc/ld.so.preload", Some("writable by group or others")),
        ("chown 1 /etc/ld.so.preload", Some("untrusted owner")),
        ("rm /etc/ld.so.preload; mkfifo /etc/ld.so.preload", Some("not a regular file")),
        ("rm /etc/ld.so.preload; mkdir /etc/ld.so.preload", Some("not a regular file")),
        (": > /etc/ld.so.preload", None),
        ("rm /etc/ld.so.preload", None),
    ] {
        let (code, out, err) = run_prog(&c, &format!("{base}{change}\n"));
        assert_eq!((code, out.as_str()), (Some(0), "hi\n"), "{change}: nothing preloaded: {err}");
        let got = drain(&log);
        match reason {
            Some(r) => {
                assert_eq!(got.len(), 1, "{change}: one record: {got:?}");
                let want = format!("]: ignored /etc/ld.so.preload ({r})");
                assert!(got[0].starts_with("<82>niji-trust[") && got[0].contains(&want), "{change}: {got:?}");
            }
            None => assert!(got.is_empty(), "{change}: no record: {got:?}"),
        }
    }
    let _ = std::fs::remove_dir_all(&c.d);
}
