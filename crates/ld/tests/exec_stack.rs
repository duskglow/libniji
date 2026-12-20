//! Objects asking for an executable stack under libniji's `ld.so` (COMPAT-19, R14-13; threat model
//! loader rule 10): refused by default with a message naming the object, the program or the
//! `dlopen` caller and the ways in; accepted under `GLIBC_TUNABLES=niji.compat.execstack=1` for a
//! program, a start-up dependency and a `dlopen`, after which the main stack and the stacks the
//! library made for threads, earlier and later, are executable and a caller-supplied stack is not
//! (the COMPAT19-TUNABLE black-box probe, tools/probe/execstack); ignored in a secure process (a
//! set-group-ID program: no root); and a C nested function taken by address (a trampoline on the
//! stack) runs only when accepted. The allowlist (COMPAT-19's amendment): a listed resolved path
//! in a trusted vendor or administrator fragment accepts the object, an administrator's fragment
//! masks the vendor's of its name, untrusted owners or modes, symbolic links and pattern-looking
//! lines count for nothing, a secure process ignores it, and a normal start reads no fragment.
//!
//! Skips (with the reason) when `cc` is absent, the products are not built, the compiler is not
//! GCC (smoke test: nested functions), or the user has no supplementary group or neither the
//! corpus directory nor the temporary directory honours the set-group-ID bit (secure test); the
//! allowlist tests skip without a user namespace with subordinate ids and overlay mounts in it,
//! and the trace test without strace.
// ARCH(x86_64): the corpus is built with the host compiler for x86_64 and run under the x86_64 loader.
#![cfg(target_arch = "x86_64")]
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "../../core/tests/support/contain.rs"]
mod contain;

use niji_ld::arch::{Arch, Native};
use niji_ld::elf::Elf;

const TUNABLE: (&str, &str) = ("GLIBC_TUNABLES", "niji.compat.execstack=1");

fn target() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

/// Build `out` from `src` with `flags` in `d`.
fn cc(d: &Path, out: &str, src: &str, flags: &[&str]) -> PathBuf {
    let c = d.join(format!("{out}.c"));
    std::fs::write(&c, src).unwrap();
    let o = d.join(out);
    let r = Command::new("cc").args(["-O1", "-fno-builtin", "-fno-stack-protector", "-fcf-protection=none"]).arg(&c).args(flags).arg("-o").arg(&o).output().unwrap();
    assert!(r.status.success(), "{out}: {}", String::from_utf8_lossy(&r.stderr));
    o
}

/// The program (the probe's logic): starts a thread on a library-made stack and one on a
/// caller-supplied stack, `dlopen`s `argv[1]` when given (printing `dlopen ok` or the `dlerror`
/// text), starts a third thread, then prints the `/proc/self/maps` permissions of the main stack,
/// the earlier thread's stack, the caller-supplied stack and the later thread's stack.
const PROG: &str = "#define _GNU_SOURCE
#include <dlfcn.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>
static void perms_of(uintptr_t a, char out[5]) {
    FILE *f = fopen(\"/proc/self/maps\", \"r\");
    char line[512];
    strcpy(out, \"????\");
    while (f && fgets(line, sizeof line, f)) {
        unsigned long lo, hi;
        char p[5];
        if (sscanf(line, \"%lx-%lx %4s\", &lo, &hi, p) == 3 && a >= lo && a < hi) { memcpy(out, p, 5); break; }
    }
    if (f) fclose(f);
}
static volatile int go;
struct slot { volatile uintptr_t at; };
static void *thr(void *arg) {
    volatile char here;
    ((struct slot *)arg)->at = (uintptr_t)&here;
    while (!go) usleep(1000);
    return 0;
}
static pthread_t start(struct slot *s, void *stack, size_t len) {
    pthread_t th;
    pthread_attr_t a;
    pthread_attr_init(&a);
    if (stack) pthread_attr_setstack(&a, stack, len);
    if (pthread_create(&th, &a, thr, s) != 0) { puts(\"pthread_create failed\"); _exit(3); }
    while (!s->at) usleep(1000);
    return th;
}
int main(int argc, char **argv) {
    volatile char here;
    char m[5], a[5], u[5], c[5];
    struct slot sa = {0}, su = {0}, sc = {0};
    size_t len = 1 << 20;
    void *own = mmap(0, len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    pthread_t ta = start(&sa, 0, 0), tu = start(&su, own, len), tc;
    if (argc > 1) {
        void *h = dlopen(argv[1], RTLD_NOW);
        if (h) puts(\"dlopen ok\"); else printf(\"dlopen: %s\\n\", dlerror());
    }
    tc = start(&sc, 0, 0);
    perms_of((uintptr_t)&here, m);
    perms_of(sa.at, a);
    perms_of(su.at, u);
    perms_of(sc.at, c);
    printf(\"main %s before %s own-stack %s after %s\\n\", m, a, u, c);
    go = 1;
    pthread_join(ta, 0);
    pthread_join(tu, 0);
    pthread_join(tc, 0);
    return 0;
}
";

/// The stack permissions once an executable stack is accepted (the probe): every stack the library
/// made is executable, the caller-supplied one is not.
const EXEC: &str = "main rwxp before rwxp own-stack rw-p after rwxp\n";
/// The stack permissions when nothing asked (or the request was refused).
const PLAIN: &str = "main rw-p before rw-p own-stack rw-p after rw-p\n";

/// A corpus: its scratch directory, `ld.so`, and the link flags of a program (the last three: the
/// C library, `ld.so` and `-lgcc`).
struct Corpus {
    d: PathBuf,
    ld: PathBuf,
    flags: Vec<String>,
}

/// The corpus in a new scratch directory holding `libx.so` (asks for an executable stack) and libc
/// named by path; `None` with the reason printed.
fn corpus(name: &str) -> Option<Corpus> {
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
    let d = target().join(format!("ld-exec-stack-{name}-{}", std::process::id()));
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
    let libc_s = libc.to_str().unwrap().to_owned();
    cc(&d, "libx.so", "int x_fn(void) { return 1; }\n", &["-nostdlib", "-fPIC", "-shared", "-Wl,-z,execstack", "-Wl,-soname,libx.so", &libc_s]);
    let flags = vec![
        "-nostdlib".to_owned(),
        "-fPIE".to_owned(),
        "-pie".to_owned(),
        "-Wl,--no-as-needed".to_owned(),
        format!("-Wl,--dynamic-linker={}", ld.display()),
        lib.join("niji-crt1.o").to_str().unwrap().to_owned(),
        format!("-L{}", d.display()),
        format!("-Wl,-rpath,{}", d.display()),
    ];
    Some(Corpus { d, ld, flags: [flags, vec![libc_s, lib.join(Native::INTERP).to_str().unwrap().to_owned(), "-lgcc".to_owned()]].concat() })
}

impl Corpus {
    /// Build program `out` from `src`, with `extra` link flags before the C library.
    fn prog(&self, out: &str, src: &str, extra: &[&str]) -> PathBuf {
        let (head, tail) = self.flags.split_at(self.flags.len() - 3);
        let flags: Vec<&str> = head.iter().map(String::as_str).chain(extra.iter().copied()).chain(tail.iter().map(String::as_str)).collect();
        cc(&self.d, out, src, &flags)
    }

    fn lib(&self) -> String {
        self.d.join("libx.so").to_str().unwrap().to_owned()
    }
}

/// Run `cmd` with only `env` in its environment.
fn run(mut cmd: Command, env: &[(&str, &str)]) -> Output {
    cmd.env_clear();
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

/// (exit status, standard output, standard error).
fn result(o: &Output) -> (Option<i32>, String, String) {
    (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

/// The sentence every refusal ends with: the tunable and the allowlist, naming both directories.
const WAYS: &str = "to accept it, start the process with GLIBC_TUNABLES=niji.compat.execstack=1, or list its resolved path in a root-owned fragment /etc/niji/execstack.d/*.conf or /usr/lib/niji/execstack.d/*.conf (COMPAT-19; neither is honoured in a secure process)\n";

/// The refusal of a program asking for an executable stack: status 127, the program named.
fn refused_program(o: &Output, prog: &Path, what: &str) {
    let want = format!("ld.so: {}: the program asks for an executable stack (PT_GNU_STACK with PF_X); refused; {WAYS}", prog.display());
    assert_eq!(result(o), (Some(127), String::new(), want), "{what}");
}

/// no spec clause (COMPAT-19, R14-13). A program linked with `-z execstack`: refused by default
/// (run directly and as `ld.so`'s argument) naming the program and both ways in; with the tunable
/// it runs and every library-made stack is executable, whether the kernel set up the stack for it
/// (run directly) or `ld.so` was the program the kernel started (the loader changes the main stack).
#[test]
fn exec_stack_program() {
    let Some(c) = corpus("program") else { return };
    let p = c.prog("prog-x", PROG, &["-Wl,-z,execstack"]);
    refused_program(&run(Command::new(&p), &[]), &p, "direct, default");
    let mut via = Command::new(&c.ld);
    via.arg(&p);
    refused_program(&run(via, &[]), &p, "through ld.so, default");
    refused_program(&run(Command::new(&p), &[("GLIBC_TUNABLES", "niji.compat.execstack=0")]), &p, "direct, tunable 0");
    assert_eq!(result(&run(Command::new(&p), &[TUNABLE])), (Some(0), EXEC.to_owned(), String::new()), "direct, tunable");
    let mut via = Command::new(&c.ld);
    via.arg(&p);
    assert_eq!(result(&run(via, &[TUNABLE])), (Some(0), EXEC.to_owned(), String::new()), "through ld.so, tunable");
    let _ = std::fs::remove_dir_all(&c.d);
}

/// no spec clause (COMPAT-19, R14-13). A start-up dependency linked with `-z execstack`: refused by
/// default naming the dependency and the program needing it; with the tunable the program runs
/// and every library-made stack is executable (the kernel made the program's own stack
/// non-executable: the loader changed it). A program asking for nothing is unchanged.
#[test]
fn exec_stack_dependency() {
    let Some(c) = corpus("dependency") else { return };
    let p = c.prog("prog-dep", PROG, &["-l:libx.so"]);
    let want = format!("{}: error while loading shared libraries: {}: the object asks for an executable stack (PT_GNU_STACK with PF_X); refused; {WAYS}", p.display(), c.lib());
    assert_eq!(result(&run(Command::new(&p), &[])), (Some(127), String::new(), want), "default");
    assert_eq!(result(&run(Command::new(&p), &[TUNABLE])), (Some(0), EXEC.to_owned(), String::new()), "tunable");
    let plain = c.prog("prog", PROG, &[]);
    assert_eq!(result(&run(Command::new(&plain), &[TUNABLE])), (Some(0), PLAIN.to_owned(), String::new()), "nothing asks, tunable");
    let _ = std::fs::remove_dir_all(&c.d);
}

/// no spec clause (COMPAT-19, R14-13). `dlopen` of a library asking for an executable stack after
/// threads exist: by default it fails with the `dlerror` text naming the object, the caller and
/// the ways in, and no stack changes; with the tunable it opens, and the main stack, the earlier
/// thread's stack and the later thread's stack are executable, the caller-supplied stack is not.
#[test]
fn exec_stack_dlopen() {
    let Some(c) = corpus("dlopen") else { return };
    let p = c.prog("prog", PROG, &[]);
    let x = c.lib();
    let mut cmd = Command::new(&p);
    cmd.arg(&x);
    let want = format!("dlopen: {x}: the object asks for an executable stack (PT_GNU_STACK with PF_X); refused (dlopen called from {}); {WAYS}{PLAIN}", p.display());
    assert_eq!(result(&run(cmd, &[])), (Some(0), want, String::new()), "default");
    let mut cmd = Command::new(&p);
    cmd.arg(&x);
    assert_eq!(result(&run(cmd, &[TUNABLE])), (Some(0), format!("dlopen ok\n{EXEC}"), String::new()), "tunable");
    let _ = std::fs::remove_dir_all(&c.d);
}

/// no spec clause (COMPAT-19, R14-13; the tunable is not honoured in a secure process, as
/// COMPAT-12). A set-group-ID copy of the program asking for an executable stack, and of the
/// program `dlopen`ing such a library, are refused with the tunable set.
#[test]
fn exec_stack_secure_ignores_tunable() {
    let Some(c) = corpus("secure") else { return };
    let id = |a: &str| String::from_utf8(Command::new("id").arg(a).output().unwrap().stdout).unwrap();
    let primary = id("-g").trim().to_owned();
    let Some(group) = id("-G").split_whitespace().find(|g| *g != primary).map(str::to_owned) else {
        let _ = std::fs::remove_dir_all(&c.d);
        return eprintln!("SKIP: the user has no supplementary group (a set-group-ID file needs one without root)");
    };
    let px = c.prog("prog-x", PROG, &["-Wl,-z,execstack"]);
    let pd = c.prog("prog", PROG, &[]);
    // The kernel ignores the bit on a `nosuid` file system and under no_new_privs. The programs
    // name their libraries and interpreter by absolute path, so copies in another directory run the
    // same: try the corpus directory, then one under the temporary directory, and keep the first
    // where a set-group-ID copy of a small program reports AT_SECURE.
    let tmp = std::env::temp_dir().join(format!("niji-ld-exec-stack-secure-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let secure = "#include <stdio.h>\n#include <sys/auxv.h>\nint main(void) { printf(\"%lu\\n\", getauxval(AT_SECURE)); return 0; }\n";
    let probe = c.prog("secure", secure, &[]);
    let mut found = None;
    for dir in [c.d.clone(), tmp.clone()] {
        if std::fs::create_dir_all(&dir).is_err() {
            continue;
        }
        let copies: Vec<PathBuf> = [(&probe, "secure-sgid"), (&px, "prog-x-sgid"), (&pd, "prog-sgid")]
            .into_iter()
            .map(|(from, to)| {
                let p = dir.join(to);
                std::fs::copy(from, &p).unwrap();
                assert!(Command::new("chgrp").arg(&group).arg(&p).status().unwrap().success());
                assert!(Command::new("chmod").arg("g+s").arg(&p).status().unwrap().success());
                p
            })
            .collect();
        if result(&run(Command::new(&copies[0]), &[])) == (Some(0), "1\n".to_owned(), String::new()) {
            found = Some(copies);
            break;
        }
    }
    let Some(copies) = found else {
        let _ = (std::fs::remove_dir_all(&c.d), std::fs::remove_dir_all(&tmp));
        return eprintln!("SKIP: the kernel did not set AT_SECURE for a set-group-ID program in {} or {} (nosuid file system or no_new_privs)", c.d.display(), tmp.display());
    };
    refused_program(&run(Command::new(&copies[1]), &[TUNABLE]), &copies[1], "secure program, tunable");
    let x = c.lib();
    let mut cmd = Command::new(&copies[2]);
    cmd.arg(&x);
    let want = format!("dlopen: {x}: the object asks for an executable stack (PT_GNU_STACK with PF_X); refused (dlopen called from {}); {WAYS}{PLAIN}", copies[2].display());
    assert_eq!(result(&run(cmd, &[TUNABLE])), (Some(0), want, String::new()), "secure dlopen, tunable");
    let _ = (std::fs::remove_dir_all(&c.d), std::fs::remove_dir_all(&tmp));
}

/// no spec clause (COMPAT-19; the gcc execution tests behind the request). A C nested function
/// taken by address calls through a trampoline GCC writes on the stack, and GCC marks the object
/// as asking for an executable stack: refused by default, and with the tunable the call through
/// the trampoline returns, on the main thread and on a library-made thread's stack.
#[test]
fn exec_stack_nested_function_smoke() {
    let gcc = Command::new("cc").arg("-v").output().is_ok_and(|o| String::from_utf8_lossy(&o.stderr).contains("gcc version"));
    if !gcc {
        return eprintln!("SKIP: the system C compiler is not GCC (C nested functions are a GCC extension)");
    }
    let Some(c) = corpus("nested") else { return };
    let src = "#include <pthread.h>
#include <stdio.h>
static int through(int k) {
    int add(int x) { return x + k; }
    int (*volatile fp)(int) = add;
    return fp(40);
}
static void *thr(void *arg) { (void)arg; return (void *)(long)through(3); }
int main(int argc, char **argv) {
    (void)argv;
    pthread_t t;
    void *r = 0;
    if (pthread_create(&t, 0, thr, 0) != 0 || pthread_join(t, &r) != 0) return 3;
    printf(\"main %d thread %ld\\n\", through(argc + 1), (long)r);
    return 0;
}
";
    let p = c.prog("nested", src, &[]);
    refused_program(&run(Command::new(&p), &[]), &p, "default");
    assert_eq!(result(&run(Command::new(&p), &[TUNABLE])), (Some(0), "main 42 thread 43\n".to_owned(), String::new()), "tunable");
    let _ = std::fs::remove_dir_all(&c.d);
}

// The allowlist (COMPAT-19's amendment, owner ruling 2026-11-20). Its directories are system
// paths owned by root, so each case runs in a new user and mount namespace (`contain::user_ids`,
// where the user is root and may change owners within its subordinate ids) with a writable
// overlay on `/etc` and `/usr/lib` and the object on a fresh tmpfs. In the namespace, root is the
// user's own id: "root-owned" means owned by the namespace's root, as the loader sees it there.

/// The administrator's fragments.
const ADMIN: &str = "/etc/niji/execstack.d";
/// The vendor's fragments.
const VENDOR: &str = "/usr/lib/niji/execstack.d";

/// The namespace's base (`$D` the corpus directory, `$LD` the loader): pivots to a fresh
/// namespace-root-owned tmpfs root with `/usr` owned by root and writable overlays on `/etc` and
/// `/usr/lib`, so every ancestor from `/` to `/usr/lib/niji/obj/libx.so` and both fragment
/// directories are namespace-root-owned (mode 0755).
const NS_BASE: &str = r#"set -e
PATH="$PATH:/usr/sbin:/sbin"
mount -t tmpfs -o mode=0755 t "$D/ns"
mkdir -m 0755 "$D/ns/root" "$D/ns/ue" "$D/ns/we" "$D/ns/ul" "$D/ns/wl"
mount -t tmpfs -o mode=0755 t "$D/ns/root"
R="$D/ns/root"
mkdir -m 0755 "$R/old" "$R/etc" "$R/usr" "$R/usr/lib" "$R/proc" "$R/dev" "$R/run" "$R/tmp"
mount -t overlay o -o "lowerdir=/etc,upperdir=$D/ns/ue,workdir=$D/ns/we" "$R/etc"
# the host's cache shows an unmapped owner here and would add a record to every case
rm -f "$R/etc/ld.so.cache"
mount -t overlay o -o "lowerdir=/usr/lib,upperdir=$D/ns/ul,workdir=$D/ns/wl" "$R/usr/lib"
for e in /usr/*; do
  b=$(basename "$e")
  [ "$b" = lib ] && continue
  if [ -L "$e" ]; then
    ln -s "$(readlink "$e")" "$R/usr/$b"
  elif [ -d "$e" ]; then
    mkdir -m 0755 "$R/usr/$b"
    mount --rbind "$e" "$R/usr/$b"
  fi
done
for b in bin sbin lib lib64 lib32 libx32; do
  e="/$b"
  if [ -L "$e" ]; then
    ln -s "$(readlink "$e")" "$R/$b"
  elif [ -d "$e" ]; then
    mkdir -m 0755 "$R/$b"
    mount --rbind "$e" "$R/$b"
  fi
done
mount -t proc proc "$R/proc"
case "$D" in
  /dev/*)
    mount -t tmpfs -o mode=0755 t "$R/dev"
    for n in null zero urandom; do
      [ -e "/dev/$n" ] && touch "$R/dev/$n" && mount --bind "/dev/$n" "$R/dev/$n"
    done
    if [ -L /dev/log ]; then
      ln -s "$(readlink /dev/log)" "$R/dev/log"
    elif [ -e /dev/log ]; then
      touch "$R/dev/log" && mount --bind /dev/log "$R/dev/log"
    fi
    ;;
  *)
    mount --rbind /dev "$R/dev"
    ;;
esac
if [ -e /dev/log ] || [ -L /dev/log ]; then
  t=$(readlink -f /dev/log || true)
  case "$t" in
    /dev/*) ;;
    /*) mkdir -p "$R$(dirname "$t")" ;;
  esac
fi
T=$(dirname "$D")
mkdir -p "$R$T"
mount --bind "$T" "$R$T"
LDDIR=$(dirname "$LD")
if [ ! -e "$R$LDDIR" ]; then
  mkdir -p "$R$LDDIR"
  mount --bind "$LDDIR" "$R$LDDIR"
fi
cd "$R"
pivot_root . old
cd /
umount -l /old
rmdir /old 2>/dev/null || true
mkdir -p /etc/niji/execstack.d /usr/lib/niji/execstack.d /usr/lib/niji/obj
chmod 0755 /etc /etc/niji /etc/niji/execstack.d /usr /usr/lib /usr/lib/niji /usr/lib/niji/execstack.d /usr/lib/niji/obj
cp "$D/libx.so" /usr/lib/niji/obj/libx.so"#;

/// Whether this system can run the namespace cases; prints the reason when not.
fn ns_ok(c: &Corpus) -> bool {
    if !contain::user_ids("true").output().is_ok_and(|o| o.status.success()) {
        eprintln!("SKIP: no setpriv, or no user namespace with subordinate ids (unshare -r --map-auto)");
        return false;
    }
    match ns(c, "", &["true"]).status.code() {
        Some(0) => true,
        _ => {
            eprintln!("SKIP: no tmpfs or overlay mount in a user namespace");
            false
        }
    }
}

/// Run `argv` (`env -i` words: `NAME=value` first) after the shell commands `setup`, in a new
/// namespace on the base [`NS_BASE`], contained (`contain::user_ids`: ended with this process).
/// Status 98: the base failed; a failing setup panics.
fn ns(c: &Corpus, setup: &str, argv: &[&str]) -> Output {
    std::fs::create_dir_all(c.d.join("ns")).unwrap();
    let script = format!("umask 022\n({NS_BASE}\n) || exit 98\ncd /\n(set -e\n{setup}\n) || exit 99\nexec env -i \"$@\"\n");
    let o = contain::user_ids("sh").args(["-c", &script, "sh"]).args(argv).env("D", &c.d).env("LD", &c.ld).output().unwrap();
    assert_ne!(o.status.code(), Some(99), "setup failed: {setup}: {}", String::from_utf8_lossy(&o.stderr));
    o
}

/// `/usr/lib/niji/obj/<name>`: a path whose ancestors from `/` are all trusted in the namespace.
fn obj(_c: &Corpus, name: &str) -> String {
    format!("/usr/lib/niji/obj/{name}")
}

/// The setup writing fragment `dir/name` holding `body` (shell-quoted with single quotes).
fn fragment(dir: &str, name: &str, body: &str) -> String {
    format!("printf %s '{}' > {dir}/{name}\n", body.replace('\'', r"'\''"))
}

/// `PROG` `dlopen`ing `path`, run in the namespace after `setup` with `env` set.
fn ns_dlopen(c: &Corpus, p: &Path, setup: &str, env: &[&str], path: &str) -> (Option<i32>, String, String) {
    let argv: Vec<&str> = env.iter().copied().chain([p.to_str().unwrap(), path]).collect();
    result(&ns(c, setup, &argv))
}

/// The accepted `dlopen`: it opens and every library-made stack is executable; `log` on stderr.
fn opened(log: &str) -> (Option<i32>, String, String) {
    (Some(0), format!("dlopen ok\n{EXEC}"), log.to_owned())
}

/// The refused `dlopen` of `path` by `p`: the `dlerror` text, no stack changed.
fn refused(p: &Path, path: &str) -> (Option<i32>, String, String) {
    (Some(0), format!("dlopen: {path}: the object asks for an executable stack (PT_GNU_STACK with PF_X); refused (dlopen called from {}); {WAYS}{PLAIN}", p.display()), String::new())
}

/// The `LD_DEBUG=execstack` line of an acceptance.
fn logged(path: &str, frag: &str) -> String {
    format!("ld.so: execstack: {path}: accepted, listed in {frag}\n")
}

/// no spec clause (COMPAT-19 amendment). A `dlopen`ed library listed by its resolved path in a
/// vendor fragment, or in an administrator's fragment, opens and makes the stacks executable; a
/// listed path among other lines, as the last line without a newline, counts; `LD_DEBUG=execstack`
/// (or `all`) logs the acceptance naming the fragment, other categories and no variable log
/// nothing. Not listed, listed in a file not named `*.conf` or a hidden `.conf` file: refused. A
/// listed object over 1 MiB is accepted (the size bound is the fragments').
#[test]
fn exec_stack_allowlist_accepts() {
    let Some(c) = corpus("allow") else { return };
    if !ns_ok(&c) {
        return;
    }
    let p = c.prog("prog", PROG, &[]);
    let x = obj(&c, "libx.so");
    let line = format!("{x}\n");
    let vendor = fragment(VENDOR, "x.conf", &line);
    let admin = fragment(ADMIN, "x.conf", &line);
    assert_eq!(ns_dlopen(&c, &p, "", &[], &x), refused(&p, &x), "not listed");
    assert_eq!(ns_dlopen(&c, &p, &vendor, &[], &x), opened(""), "vendor");
    assert_eq!(ns_dlopen(&c, &p, &vendor, &["LD_DEBUG=execstack"], &x), opened(&logged(&x, &format!("{VENDOR}/x.conf"))), "vendor, logged");
    // `all` also asks for the `libs` category: its search lines are left aside.
    let (rc, out, err) = ns_dlopen(&c, &p, &admin, &["LD_DEBUG=files,all"], &x);
    let err: String = err.lines().filter(|l| !l.starts_with("ld.so: libs: ")).map(|l| format!("{l}\n")).collect();
    assert_eq!((rc, out, err), opened(&logged(&x, &format!("{ADMIN}/x.conf"))), "admin, logged under all");
    assert_eq!(ns_dlopen(&c, &p, &admin, &["LD_DEBUG=files"], &x), opened(""), "admin, another category");
    let among = fragment(ADMIN, "y.conf", &format!("/nothing/libx.so\n{x}x\n\n{x}"));
    assert_eq!(ns_dlopen(&c, &p, &among, &[], &x), opened(""), "among other lines, no final newline");
    for (name, what) in [("x.conf.off", "not *.conf"), (".x.conf", "hidden"), ("x.conf~", "backup")] {
        assert_eq!(ns_dlopen(&c, &p, &fragment(ADMIN, name, &line), &[], &x), refused(&p, &x), "{what}");
    }
    // A listed object is not size-bounded (only fragments are): 2 MiB, past a fragment's 1 MiB.
    let big = obj(&c, "libbig.so");
    let setup = format!("cp {x} {big}\ntruncate -s 2M {big}\n{}", fragment(VENDOR, "big.conf", &format!("{big}\n")));
    assert_eq!(ns_dlopen(&c, &p, &setup, &[], &big), opened(""), "object over 1 MiB");
    let _ = std::fs::remove_dir_all(&c.d);
}

/// no spec clause (COMPAT-19 amendment). An administrator's fragment replaces the vendor fragment
/// of the same name: an empty one masks it, one listing something else replaces it, a symbolic
/// link of that name masks it too; a fragment of another name masks nothing.
#[test]
fn exec_stack_allowlist_masked() {
    let Some(c) = corpus("mask") else { return };
    if !ns_ok(&c) {
        return;
    }
    let p = c.prog("prog", PROG, &[]);
    let x = obj(&c, "libx.so");
    let vendor = fragment(VENDOR, "x.conf", &format!("{x}\n"));
    for (admin, what) in [
        (fragment(ADMIN, "x.conf", ""), "masked by an empty file"),
        (fragment(ADMIN, "x.conf", "/nothing/libx.so\n"), "replaced"),
        (format!("ln -s {VENDOR}/x.conf {ADMIN}/x.conf\n"), "masked by a symbolic link to it"),
    ] {
        assert_eq!(ns_dlopen(&c, &p, &format!("{vendor}{admin}"), &[], &x), refused(&p, &x), "{what}");
    }
    assert_eq!(ns_dlopen(&c, &p, &format!("{vendor}{}", fragment(ADMIN, "y.conf", "")), &[], &x), opened(""), "another name masks nothing");
    let _ = std::fs::remove_dir_all(&c.d);
}

/// no spec clause (COMPAT-19 amendment: trusted only if the fragment, the object and their
/// directories are root-owned and not group- or other-writable). Each of those owned by another
/// user, or writable by its group or by others, makes the listing count for nothing; a trusted
/// setup with the same steps otherwise is accepted (the control).
#[test]
fn exec_stack_allowlist_untrusted() {
    let Some(c) = corpus("trust") else { return };
    if !ns_ok(&c) {
        return;
    }
    let p = c.prog("prog", PROG, &[]);
    let x = obj(&c, "libx.so");
    let frag = format!("{ADMIN}/x.conf");
    let listed = fragment(ADMIN, "x.conf", &format!("{x}\n"));
    let dir = "/usr/lib/niji/obj";
    assert_eq!(ns_dlopen(&c, &p, &format!("{listed}chown 0:0 {frag} {x}\nchmod 0644 {frag}\n"), &[], &x), opened(""), "control");
    for (change, what) in [
        (format!("chown 1 {frag}"), "fragment owned by another user"),
        (format!("chmod g+w {frag}"), "fragment group-writable"),
        (format!("chmod o+w {frag}"), "fragment other-writable"),
        (format!("chown 1 {x}"), "object owned by another user"),
        (format!("chmod o+w {x}"), "object other-writable"),
        (format!("chmod g+w {x}"), "object group-writable"),
        (format!("chown 1 {dir}"), "object directory owned by another user"),
        (format!("chmod g+w {dir}"), "object directory group-writable"),
        (format!("chmod o+w {ADMIN}"), "fragment directory other-writable"),
        (format!("chown 1 {ADMIN}"), "fragment directory owned by another user"),
    ] {
        assert_eq!(ns_dlopen(&c, &p, &format!("{listed}{change}\n"), &[], &x), refused(&p, &x), "{what}");
    }
    // An untrusted vendor directory: its fragments count for nothing, the admin's still do.
    let vendor = fragment(VENDOR, "v.conf", &format!("{x}\n"));
    assert_eq!(ns_dlopen(&c, &p, &format!("{vendor}chmod g+w {VENDOR}\n"), &[], &x), refused(&p, &x), "vendor directory group-writable");
    assert_eq!(ns_dlopen(&c, &p, &format!("{vendor}{listed}chmod g+w {VENDOR}\n"), &[], &x), opened(""), "admin fragment, vendor directory untrusted");
    let _ = std::fs::remove_dir_all(&c.d);
}

/// no spec clause (COMPAT-19 amendment: one exact resolved path, after symbolic links). A library
/// opened through a symbolic link is accepted when its resolved path is listed (and logged under
/// it), refused when only the link's path is listed; a fragment that is a symbolic link to a
/// trusted file listing the library is not read.
#[test]
fn exec_stack_allowlist_symlink() {
    let Some(c) = corpus("link") else { return };
    if !ns_ok(&c) {
        return;
    }
    let p = c.prog("prog", PROG, &[]);
    let x = obj(&c, "libx.so");
    let link = obj(&c, "link.so");
    let mk = format!("ln -s libx.so {link}\n");
    let frag = format!("{ADMIN}/x.conf");
    assert_eq!(ns_dlopen(&c, &p, &format!("{mk}{}", fragment(ADMIN, "x.conf", &format!("{x}\n"))), &["LD_DEBUG=execstack"], &link), opened(&logged(&x, &frag)), "resolved path listed");
    assert_eq!(ns_dlopen(&c, &p, &format!("{mk}{}", fragment(ADMIN, "x.conf", &format!("{link}\n"))), &[], &link), refused(&p, &link), "link path listed");
    let real = format!("{}/ns/real.list", c.d.display());
    let linked = format!("printf '%s\\n' {x} > {real}\nln -s {real} {frag}\n");
    assert_eq!(ns_dlopen(&c, &p, &linked, &[], &x), refused(&p, &x), "symlinked fragment");
    let _ = std::fs::remove_dir_all(&c.d);
}

/// no spec clause (COMPAT-19 amendment: no patterns; one exact path per line). Lines that look
/// like patterns, or the path with a trailing slash, a trailing space, a leading space or a
/// carriage return, do not list the library; a library whose name is literally `*.so` is
/// accepted by the line naming it.
#[test]
fn exec_stack_allowlist_literal() {
    let Some(c) = corpus("literal") else { return };
    if !ns_ok(&c) {
        return;
    }
    let p = c.prog("prog", PROG, &[]);
    let x = obj(&c, "libx.so");
    let dir = "/usr/lib/niji/obj";
    for line in [format!("{dir}/*.so"), format!("{dir}/libx.s?"), format!("{dir}/lib[x].so"), format!("{dir}/"), format!("{dir}/*"), format!("{x} "), format!(" {x}"), format!("{x}\r"), "*".to_owned()] {
        assert_eq!(ns_dlopen(&c, &p, &fragment(ADMIN, "x.conf", &format!("{line}\n")), &[], &x), refused(&p, &x), "line {line:?}");
    }
    let star = obj(&c, "*.so");
    let setup = format!("cp {x} '{star}'\n{}", fragment(ADMIN, "x.conf", &format!("{star}\n")));
    assert_eq!(ns_dlopen(&c, &p, &setup, &[], &star), opened(""), "a file named *.so");
    let _ = std::fs::remove_dir_all(&c.d);
}

/// no spec clause (COMPAT-19 amendment: ignored in an `AT_SECURE` process). A set-group-ID copy of
/// the program `dlopen`ing a listed library, and of a listed program asking for an executable
/// stack, are refused; the same copies without the bit are accepted (the control).
#[test]
fn exec_stack_allowlist_secure() {
    let Some(c) = corpus("asecure") else { return };
    if !ns_ok(&c) {
        return;
    }
    let p = c.prog("prog", PROG, &[]);
    let px = c.prog("prog-x", PROG, &["-Wl,-z,execstack"]);
    let probe = c.prog("secure", "#include <stdio.h>\n#include <sys/auxv.h>\nint main(void) { printf(\"%lu\\n\", getauxval(AT_SECURE)); return 0; }\n", &[]);
    let x = obj(&c, "libx.so");
    let (sp, spx, sprobe) = (obj(&c, "prog"), obj(&c, "prog-x"), obj(&c, "secure"));
    let copy = format!("cp {} {sp}\ncp {} {spx}\ncp {} {sprobe}\n{}", p.display(), px.display(), probe.display(), fragment(ADMIN, "x.conf", &format!("{x}\n{spx}\n")));
    let sgid = format!("{copy}chown 0:7 {sp} {spx} {sprobe}\nchmod 2755 {sp} {spx} {sprobe}\n");
    if result(&ns(&c, &sgid, &[&sprobe])) != (Some(0), "1\n".to_owned(), String::new()) {
        let _ = std::fs::remove_dir_all(&c.d);
        return eprintln!("SKIP: the kernel did not set AT_SECURE for a set-group-ID program in the namespace");
    }
    let spath = Path::new(&sp);
    assert_eq!(ns_dlopen(&c, spath, &copy, &[], &x), opened(""), "control: dlopen");
    assert_eq!(result(&ns(&c, &copy, &[&spx])), (Some(0), EXEC.to_owned(), String::new()), "control: program");
    assert_eq!(ns_dlopen(&c, spath, &sgid, &[], &x), refused(spath, &x), "secure dlopen");
    let want = format!("ld.so: {spx}: the program asks for an executable stack (PT_GNU_STACK with PF_X); refused; {WAYS}");
    assert_eq!(result(&ns(&c, &sgid, &[&spx])), (Some(127), String::new(), want), "secure program");
    let _ = std::fs::remove_dir_all(&c.d);
}

/// no spec clause (COMPAT-19 amendment). At start: a listed program asking for an executable stack
/// runs with executable stacks, started directly and as `ld.so`'s argument; a listed start-up
/// dependency is accepted (and logged once, though the start search checks it twice) and every
/// library-made stack is executable (libniji's C library changes them before `main`); not listed,
/// the dependency is refused at start.
#[test]
fn exec_stack_allowlist_start() {
    let Some(c) = corpus("astart") else { return };
    if !ns_ok(&c) {
        return;
    }
    // liby.so is found only in the trusted object directory (rpath), not in the corpus directory.
    let ydir = c.d.join("y");
    std::fs::create_dir_all(&ydir).unwrap();
    let libc = &c.flags[c.flags.len() - 3];
    cc(&ydir, "liby.so", "int y_fn(void) { return 1; }\n", &["-nostdlib", "-fPIC", "-shared", "-Wl,-z,execstack", "-Wl,-soname,liby.so", libc]);
    let objdir = "/usr/lib/niji/obj";
    let rpath = format!("-Wl,-rpath,{objdir}");
    let lflag = format!("-L{}", ydir.display());
    let pd = c.prog("prog-dep", PROG, &[&lflag, "-l:liby.so", &rpath]);
    let px = c.prog("prog-x", PROG, &["-Wl,-z,execstack"]);
    let (y, spx) = (obj(&c, "liby.so"), obj(&c, "prog-x"));
    let copy = format!("cp {} {y}\ncp {} {spx}\n", ydir.join("liby.so").display(), px.display());
    let pd_s = pd.to_str().unwrap();
    let want = format!("{pd_s}: error while loading shared libraries: {y}: the object asks for an executable stack (PT_GNU_STACK with PF_X); refused; {WAYS}");
    assert_eq!(result(&ns(&c, &copy, &[pd_s])), (Some(127), String::new(), want), "dependency not listed");
    let listed = format!("{copy}{}", fragment(VENDOR, "y.conf", &format!("{y}\n{spx}\n")));
    let log = logged(&y, &format!("{VENDOR}/y.conf"));
    assert_eq!(result(&ns(&c, &listed, &["LD_DEBUG=execstack", pd_s])), (Some(0), EXEC.to_owned(), log), "dependency listed");
    assert_eq!(result(&ns(&c, &listed, &[&spx])), (Some(0), EXEC.to_owned(), String::new()), "program listed, direct");
    assert_eq!(result(&ns(&c, &listed, &[c.ld.to_str().unwrap(), &spx])), (Some(0), EXEC.to_owned(), String::new()), "program listed, through ld.so");
    let _ = std::fs::remove_dir_all(&c.d);
}

/// no spec clause (COMPAT-19 amendment: read only on the `PT_GNU_STACK` executable branch; cost
/// none on a normal start, ruling #6941). Traced in the namespace, with a trusted object directory
/// holding the program and the library and both fragment directories present: a start and a
/// `dlopen` of a library asking for nothing name no fragment directory; the refused `dlopen` of the unlisted `libx.so` reads both (the
/// control: the trace sees the reads when they happen).
#[test]
fn exec_stack_allowlist_not_read_on_normal_start() {
    let strace = std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join("strace")).find(|s| s.is_file()));
    let Some(strace) = strace else {
        return eprintln!("SKIP: no strace to trace the file system calls");
    };
    let Some(c) = corpus("quiet") else { return };
    if !ns_ok(&c) {
        return;
    }
    let p = c.prog("prog", PROG, &[]);
    cc(&c.d, "libz.so", "int z_fn(void) { return 1; }\n", &["-nostdlib", "-fPIC", "-shared", "-Wl,-soname,libz.so", &c.flags[c.flags.len() - 3]]);
    let z = obj(&c, "libz.so");
    // In the trusted directory, so that a read on these paths would reach the fragment directories.
    let sp = obj(&c, "prog");
    let setup = format!("cp {}/libz.so {z}\ncp {} {sp}\n", c.d.display(), p.display());
    let trace = |arg: Option<&str>, n: &str| -> Option<String> {
        let out = c.d.join(format!("trace-{n}"));
        let argv: Vec<&str> = [strace.to_str().unwrap(), "-f", "-qq", "-e", "trace=%file", "-o", out.to_str().unwrap(), &sp].into_iter().chain(arg).collect();
        let o = ns(&c, &setup, &argv);
        (o.status.code() == Some(0)).then(|| std::fs::read_to_string(&out).unwrap()).or_else(|| {
            eprintln!("SKIP: strace failed in the namespace: {}", String::from_utf8_lossy(&o.stderr));
            None
        })
    };
    let x = obj(&c, "libx.so");
    let Some(control) = trace(Some(&x), "refused") else {
        let _ = std::fs::remove_dir_all(&c.d);
        return;
    };
    assert!(control.contains(&format!("\"{ADMIN}\"")) && control.contains(&format!("\"{VENDOR}\"")), "control: the refused dlopen reads both directories:\n{control}");
    for (arg, n) in [(None, "start"), (Some(z.as_str()), "dlopen")] {
        let t = trace(arg, n).unwrap();
        assert!(!t.contains("execstack.d") && t.contains("execve("), "{n}: no fragment directory read:\n{t}");
    }
    let _ = std::fs::remove_dir_all(&c.d);
}

/// The setup that makes `/dev/log` the datagram socket `$D/log.sock` (the test's own), in the
/// namespace: the name's target (`/dev/log` is a symbolic link on some systems) sits in a directory
/// that a tmpfs replaces (not `/dev` itself: the scratch directory may be under `/dev/shm`), and
/// the socket is bind-mounted on the target. A target directly in `/dev` is bound over in place.
const LOG_SETUP: &str = "t=$(readlink -f /dev/log)
d=$(dirname \"$t\")
if [ \"$d\" != /dev ]; then mount -t tmpfs -o mode=0755 t \"$d\"; touch \"$t\"; fi
mount --bind \"$D/log.sock\" \"$t\"
";

/// no spec clause (TRUSTED-FILES-DESIGN F3: an ignored fragment or fragment directory is
/// reported, D-X.254/D-X.271; the rule is unchanged). With the control accepted and silent, a
/// fragment of another owner or writable by group or others, and a fragment directory owned by
/// another user or writable by others, each still refuse the object and make exactly one record
/// naming the file, the reason and the object.
#[test]
fn exec_stack_allowlist_reports_ignored() {
    let Some(c) = corpus("report") else { return };
    if !ns_ok(&c) {
        return;
    }
    let sock = c.d.join("log.sock");
    let log = std::os::unix::net::UnixDatagram::bind(&sock).unwrap();
    log.set_nonblocking(true).unwrap();
    let drain = || {
        let mut got = Vec::new();
        let mut b = [0u8; 2048];
        while let Ok(n) = log.recv(&mut b) {
            got.push(String::from_utf8_lossy(&b[..n]).into_owned());
        }
        got
    };
    let p = c.prog("prog", PROG, &[]);
    let x = obj(&c, "libx.so");
    let frag = format!("{ADMIN}/x.conf");
    let listed = fragment(ADMIN, "x.conf", &format!("{x}\n"));
    let base = format!("{LOG_SETUP}{listed}chown 0:0 {frag} {x}\nchmod 0644 {frag}\n");
    // The log is reachable in the namespace: skip with the reason when the overlay is not.
    let probe = ns_dlopen(&c, &p, &base, &[], &x);
    if probe != opened("") {
        eprintln!("SKIP: /dev/log cannot be replaced in the namespace: {probe:?}");
        let _ = std::fs::remove_dir_all(&c.d);
        return;
    }
    assert!(drain().is_empty(), "control: an accepted object reports nothing");
    for (change, file, reason) in [
        (format!("chmod o+w {frag}"), frag.as_str(), "writable by group or others"),
        (format!("chmod g+w {frag}"), frag.as_str(), "writable by group or others"),
        (format!("chown 1 {frag}"), frag.as_str(), "untrusted owner"),
        (format!("chmod o+w {ADMIN}"), ADMIN, "writable by group or others"),
        (format!("chown 1 {ADMIN}"), ADMIN, "untrusted owner"),
    ] {
        assert_eq!(ns_dlopen(&c, &p, &format!("{base}{change}\n"), &[], &x), refused(&p, &x), "{change}: still refused");
        let got = drain();
        assert_eq!(got.len(), 1, "{change}: one record: {got:?}");
        let want = format!("]: ignored {file} ({reason})");
        assert!(got[0].starts_with("<82>niji-trust[") && got[0].contains(&want) && got[0].ends_with(&format!("for {x}")), "{change}: {got:?}");
    }
    let _ = std::fs::remove_dir_all(&c.d);
}

/// no spec clause (COMPAT-19 amendment: every ancestor directory of a listed object must be
/// trusted and not a symlink). An object in `/usr/lib/niji/anc/sub/libx.so` where `sub` stays
/// root-owned `0755` is accepted when `anc` is root-owned `0755`, and refused when `anc` is
/// group-writable, other-writable, or owned by another user.
#[test]
fn exec_stack_allowlist_untrusted_ancestor() {
    let Some(c) = corpus("anc") else { return };
    if !ns_ok(&c) {
        return;
    }
    let p = c.prog("prog", PROG, &[]);
    let anc = "/usr/lib/niji/anc";
    let sub = "/usr/lib/niji/anc/sub";
    let x = "/usr/lib/niji/anc/sub/libx.so";
    let base = format!(
        "mkdir -p {sub}\nchmod 0755 {anc} {sub}\ncp /usr/lib/niji/obj/libx.so {x}\n{}",
        fragment(ADMIN, "anc.conf", &format!("{x}\n"))
    );
    assert_eq!(ns_dlopen(&c, &p, &base, &[], x), opened(""), "control: all ancestors trusted");
    for (change, what) in [
        (format!("chmod g+w {anc}"), "ancestor group-writable"),
        (format!("chmod o+w {anc}"), "ancestor other-writable"),
        (format!("chown 1 {anc}"), "ancestor owned by another user"),
    ] {
        assert_eq!(ns_dlopen(&c, &p, &format!("{base}{change}\n"), &[], x), refused(&p, x), "{what}");
    }
    let _ = std::fs::remove_dir_all(&c.d);
}
