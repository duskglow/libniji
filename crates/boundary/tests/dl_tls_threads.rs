//! Threads with TLS in dynamically linked programs (D-22.10).
//!
//! Two layers: (1) the TLS descriptor functions of `csys/src/machine/tlsdesc.S`, called directly
//! (each variant forced by the caller) by `oracle/tlsdesc_abi.c` through `oracle/tlsdesc_harness.S`:
//! the offset in `%rax` and every other register, the vector registers and the floating-point
//! controls unchanged, the stack aligned and misaligned; (2) a program and a shared library with TLS
//! in every model a library gets (GD, LD, IE, TLSDESC) plus the program's own (LE), threads created
//! by the program and by the library, three rounds so that later threads reuse exited threads'
//! mappings: each new thread sees every variable's initial value and zeros, its own `errno`, and
//! keeps its own values while the others write theirs. Run on the host's glibc (the reference)
//! and on libniji's `libc.so.6` under libniji's `ld.so`.
// ARCH(x86_64): the oracle and the descriptor convention are x86-64's.
#![cfg(target_arch = "x86_64")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[path = "../../core/tests/support/skip_note.rs"]
mod skip_note;
mod products;

#[path = "../../core/tests/support/scratch.rs"]
mod scratch;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A scratch directory removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(what: &str) -> Scratch {
        let d = crate::scratch::base().join(format!("{what}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Scratch(d)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        crate::scratch::release(std::path::Path::new(&self.0));
    }
}

fn cc(dir: &Path, args: &[&str]) {
    let o = Command::new("cc").current_dir(dir).args(args).output().expect("cc");
    assert!(o.status.success(), "cc {args:?}: {}", String::from_utf8_lossy(&o.stderr));
}

/// no spec clause (A. Oliva, "Thread-Local Storage Descriptors for IA32 and AMD64/EM64T";
/// the convention in tlsdesc.S's header): the static, dynamic, and on-demand slow-path descriptor
/// functions return the offset from the thread pointer in `%rax` and change no other general
/// register, no xmm/ymm/zmm/opmask register, neither MXCSR nor the x87 control word, with the
/// stack 16-byte aligned or off by 8 at the call, under resolvers that clobber all of them.
#[test]
fn tlsdesc_functions_keep_every_register_but_rax() {
    if skip_note::missing("cc") {
        skip_note::skipped("skipped: no C compiler; the TLS descriptor functions not checked");
        return;
    }
    let d = Scratch::new("niji-tlsdesc-abi");
    let oracle = root().join("crates/boundary/tests/oracle");
    let exe = d.0.join("tlsdesc_abi");
    let (abi, harness, prim) = (oracle.join("tlsdesc_abi.c"), oracle.join("tlsdesc_harness.S"), root().join("csys/src/machine/tlsdesc.S"));
    cc(&d.0, &["-O2", "-std=gnu11", "-Wall", "-Wextra", "-Werror", abi.to_str().unwrap(), harness.to_str().unwrap(), prim.to_str().unwrap(), "-o", exe.to_str().unwrap()]);
    let o = Command::new(&exe).output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success() && out.contains("tlsdesc: ok"), "TLS descriptor convention broken: {:?}\n{out}", o.status);
}

/// The library's traditional-dialect part: GD on its globals, LD on a static, IE.
const LIB_TRAD: &str = "#include <pthread.h>
__thread long t_gd_v = 0x1111;
static __thread long t_ld_v = 0x2222;
__attribute__((tls_model(\"initial-exec\"))) __thread long t_ie_v = 0x3333;
__thread char t_zero_v[256];
__thread char t_al_v[8] __attribute__((aligned(64))) = {7};
long *t_gd(void) { return &t_gd_v; }
long *t_ld(void) { return &t_ld_v; }
long *t_ie(void) { return &t_ie_v; }
char *t_zero(void) { return t_zero_v; }
char *t_al(void) { return t_al_v; }
int lib_spawn(pthread_t *t, void *(*f)(void *), void *arg) { return pthread_create(t, 0, f, arg); }
";

/// The library's descriptor-dialect part (`-mtls-dialect=gnu2`): TLSDESC on a global and a static.
const LIB_DESC: &str = "__thread long d_gd_v = 0x4444;
static __thread long d_ld_v = 0x5555;
long *t_dgd(void) { return &d_gd_v; }
long *t_dld(void) { return &d_ld_v; }
";

/// The program: exits 0 when every check holds, else a number naming the first that failed.
const PROG: &str = "#include <errno.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
extern long *t_gd(void), *t_ld(void), *t_ie(void), *t_dgd(void), *t_dld(void);
extern char *t_zero(void), *t_al(void);
extern int lib_spawn(pthread_t *, void *(*)(void *), void *);
static __thread int p_le = 5;
static __thread char p_zero[64];
#define THREADS 6
static pthread_barrier_t bar;
static int fresh(int with_errno) {
  if (p_le != 5) return 1;
  for (int i = 0; i < 64; i++) if (p_zero[i]) return 2;
  if (*t_gd() != 0x1111) return 3;
  if (*t_ld() != 0x2222) return 4;
  if (*t_ie() != 0x3333) return 5;
  if (*t_dgd() != 0x4444) return 6;
  if (*t_dld() != 0x5555) return 7;
  char *z = t_zero();
  for (int i = 0; i < 256; i++) if (z[i]) return 8;
  char *a = t_al();
  if ((uintptr_t)a % 64 || a[0] != 7) return 9;
  if (with_errno && errno != 0) return 10;
  return 0;
}
static void mark(long id) {
  p_le = (int)id; memset(p_zero, (int)id, 64);
  *t_gd() = id + 1; *t_ld() = id + 2; *t_ie() = id + 3; *t_dgd() = id + 4; *t_dld() = id + 5;
  memset(t_zero(), (int)id, 256); t_al()[0] = (char)id; errno = (int)id;
}
static int same(long id) {
  char c = (char)id;
  if (p_le != id || *t_gd() != id + 1 || *t_ld() != id + 2 || *t_ie() != id + 3 || *t_dgd() != id + 4 || *t_dld() != id + 5) return 11;
  char *z = t_zero();
  for (int i = 0; i < 64; i++) if (p_zero[i] != c) return 12;
  for (int i = 0; i < 256; i++) if (z[i] != c) return 12;
  if (t_al()[0] != c) return 13;
  if (errno != id) return 14;
  return 0;
}
static void *worker(void *arg) {
  long id = (long)arg;
  int r = fresh(1);
  if (r == 0) mark(id);
  pthread_barrier_wait(&bar);
  if (r == 0) r = same(id);
  return (void *)(intptr_t)r;
}
int main(void) {
  int r = fresh(0);
  if (r) return 20 + r;
  mark(1000);
  for (int round = 0; round < 3; round++) {
    pthread_t t[THREADS];
    pthread_barrier_init(&bar, 0, THREADS);
    for (int k = 0; k < THREADS; k++) {
      long id = 100 * (round + 1) + k + 1;
      int e = (k % 2) ? lib_spawn(&t[k], worker, (void *)id) : pthread_create(&t[k], 0, worker, (void *)id);
      if (e) { printf(\"round %d: create %d failed: %d\\n\", round, k, e); return 40; }
    }
    for (int k = 0; k < THREADS; k++) {
      void *res;
      if (pthread_join(t[k], &res)) return 41;
      if (res) { printf(\"round %d thread %d: check %ld\\n\", round, k, (long)(intptr_t)res); return 50 + (int)(intptr_t)res; }
    }
    pthread_barrier_destroy(&bar);
  }
  r = same(1000);
  if (r) return 70 + r;
  puts(\"tls threads: ok\");
  return 0;
}
";

/// Build the library and the program in `dir`: `link` are the extra link arguments (libniji's
/// `libc.so` script and its loader), `pie` the program's. Returns the program.
fn build(dir: &Path, link: &[&str], prog_link: &[&str]) -> PathBuf {
    for (name, src, dialect) in [("trad", LIB_TRAD, "-mtls-dialect=gnu"), ("desc", LIB_DESC, "-mtls-dialect=gnu2")] {
        std::fs::write(dir.join(format!("{name}.c")), src).unwrap();
        cc(dir, &["-c", "-O1", "-fPIC", dialect, &format!("{name}.c"), "-o", &format!("{name}.o")]);
    }
    // No soname: the program names the library by path (libniji's loader has no search yet).
    let lib = dir.join("libtt.so");
    let mut args = vec!["-shared", "trad.o", "desc.o", "-o", lib.to_str().unwrap()];
    args.extend(link);
    cc(dir, &args);
    let r = String::from_utf8_lossy(&Command::new("readelf").arg("-rW").arg(&lib).output().expect("readelf").stdout).into_owned();
    for kind in ["R_X86_64_DTPMOD64", "R_X86_64_DTPOFF64", "R_X86_64_TPOFF64", "R_X86_64_TLSDESC"] {
        assert!(r.contains(kind), "the library has no {kind}: the models would not all be covered\n{r}");
    }
    std::fs::write(dir.join("prog.c"), PROG).unwrap();
    let exe = dir.join("prog");
    let mut args = vec!["-O1", "prog.c", lib.to_str().unwrap(), "-o", exe.to_str().unwrap()];
    args.extend(prog_link);
    cc(dir, &args);
    exe
}

/// s22_6_c_4 (each thread its own instance of a TLS variable), s22_1_c_1 (thread creation), s27_3_c_0
/// (`__tls_get_addr`), errno per thread (§2): threads created by a dynamically linked program and
/// by its library each get every initially loaded module's TLS (GD, LD, IE, TLSDESC in the library,
/// LE in the program) initialised, zeros where the image ends, the library's 64-byte alignment, and
/// their own `errno`, in fresh and in reused thread mappings; on the reference and on libniji.
#[test]
fn threads_get_static_tls_of_every_initial_module() {
    if skip_note::missing("cc") || skip_note::missing("readelf") {
        skip_note::skipped("skipped: no C compiler or readelf; threads with TLS in dynamic programs not checked");
        return;
    }
    let host = Scratch::new("niji-tls-threads-host");
    let exe = build(&host.0, &["-pthread"], &["-pthread"]);
    let o = Command::new(&exe).output().unwrap();
    assert_eq!(o.status.code(), Some(0), "on the reference: {}", String::from_utf8_lossy(&o.stdout));

    let own = Scratch::new("niji-tls-threads");
    let (ld, libc) = products::niji_link_script(&own.0);
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let libc = libc.to_str().unwrap();
    let exe = build(&own.0, &["-nodefaultlibs", libc, "-lgcc"], &["-nodefaultlibs", &interp, libc, "-lgcc"]);
    for how in ["PT_INTERP", "ld.so PROGRAM"] {
        let o = if how == "PT_INTERP" { Command::new(&exe).output() } else { Command::new(&ld).arg(&exe).output() }.unwrap();
        assert_eq!(o.status.code(), Some(0), "on libniji ({how}): {} {}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    }
}

/// A `dlopen`ed library with initial-exec TLS (a static-surplus block, DL-16d).
const LIB_STATIC: &str = "__attribute__((tls_model(\"initial-exec\"))) __thread long a_var[8];
long *a_get(void) { return a_var; }
";

/// A `dlopen`ed library with global-dynamic TLS only (a block made at first access).
const LIB_ON_DEMAND: &str = "__thread long b_var[8] = { 0x4444, 0x4445, 0x4446, 0x4447, 0x4448, 0x4449, 0x444a, 0x444b };
long *b_get(void) { return b_var; }
";

/// Threads mark the static library's block, end, and the library is closed; the on-demand library
/// opened next takes its module ID, and the threads created then (in the ended threads'
/// mappings) must each see that library's own image. Exits 0, else a number naming the step.
const PROG_REUSE: &str = "#define _GNU_SOURCE
#include <dlfcn.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#define THREADS 4
static long *(*get)(void);
static void *touch(void *arg) {
  long *v = get();
  for (int i = 0; i < 8; i++) v[i] = (long)(intptr_t)arg;
  return 0;
}
static void *check(void *arg) {
  (void)arg;
  long *v = get();
  for (int i = 0; i < 8; i++) if (v[i] != 0x4444 + i) return (void *)(intptr_t)(1 + i);
  return 0;
}
static int round_of(void *(*fn)(void *)) {
  pthread_t t[THREADS];
  for (int k = 0; k < THREADS; k++)
    if (pthread_create(&t[k], 0, fn, (void *)(intptr_t)(0x5a5a0000L + k))) return 1;
  for (int k = 0; k < THREADS; k++) {
    void *r;
    if (pthread_join(t[k], &r)) return 2;
    if (r) { printf(\"thread %d: word %ld is not the image\\n\", k, (long)(intptr_t)r - 1); return 3; }
  }
  return 0;
}
int main(int argc, char **argv) {
  if (argc != 3) return 9;
  void *a = dlopen(argv[1], RTLD_NOW);
  if (!a) { printf(\"dlopen: %s\\n\", dlerror()); return 10; }
  size_t ida = 0, idb = 0;
  if (dlinfo(a, RTLD_DI_TLS_MODID, &ida)) return 11;
  get = (long *(*)(void))dlsym(a, \"a_get\");
  if (!get || round_of(touch)) return 12;
  if (dlclose(a)) return 13;
  void *b = dlopen(argv[2], RTLD_NOW);
  if (!b) { printf(\"dlopen: %s\\n\", dlerror()); return 14; }
  if (dlinfo(b, RTLD_DI_TLS_MODID, &idb)) return 15;
  get = (long *(*)(void))dlsym(b, \"b_get\");
  if (!get) return 16;
  int r = round_of(check);
  if (r) return 20 + r;
  printf(\"module ids: %zu %zu\\n\", ida, idb);
  return 0;
}
";

/// s27_3_c_0 (the block of a module loaded by `dlopen` is allocated on first access), s22_6_c_4
/// (each thread its own instance): a module made per thread at first access that takes the
/// ID of an unloaded static-surplus module gives threads created in ended threads' mappings
/// its own image, not the old module's block (the reused mapping's area below the thread pointer
/// is not cleared, D-22.25); on the reference and on libniji, where the ID is checked to be reused.
#[test]
fn a_reused_mapping_gets_its_own_block_of_a_module_on_a_reused_id() {
    if skip_note::missing("cc") {
        skip_note::skipped("skipped: no C compiler; on-demand TLS in reused thread mappings not checked");
        return;
    }
    let build = |dir: &Path, lib_link: &[&str], prog_link: &[&str]| -> PathBuf {
        for (name, src, model) in [("static", LIB_STATIC, "-ftls-model=initial-exec"), ("demand", LIB_ON_DEMAND, "-ftls-model=global-dynamic")] {
            std::fs::write(dir.join(format!("{name}.c")), src).unwrap();
            let (src, so) = (format!("{name}.c"), format!("lib{name}.so"));
            let mut args = vec!["-O1", "-fPIC", "-shared", model, &src, "-o", &so];
            args.extend(lib_link);
            cc(dir, &args);
        }
        std::fs::write(dir.join("reuse.c"), PROG_REUSE).unwrap();
        let mut args = vec!["-O1", "reuse.c", "-o", "reuse"];
        args.extend(prog_link);
        cc(dir, &args);
        dir.join("reuse")
    };
    let host = Scratch::new("niji-tls-reuse-host");
    let exe = build(&host.0, &[], &["-pthread", "-ldl"]);
    let o = Command::new(&exe).arg(host.0.join("libstatic.so")).arg(host.0.join("libdemand.so")).output().unwrap();
    assert_eq!(o.status.code(), Some(0), "on the reference: {}", String::from_utf8_lossy(&o.stdout));

    let own = Scratch::new("niji-tls-reuse");
    let (ld, libc) = products::niji_link_script(&own.0);
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let libc = libc.to_str().unwrap();
    let exe = build(&own.0, &["-nodefaultlibs", libc, "-lgcc"], &["-nodefaultlibs", &interp, libc, "-lgcc"]);
    let o = Command::new(&exe).arg(own.0.join("libstatic.so")).arg(own.0.join("libdemand.so")).output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(0), "on libniji: {out} {}", String::from_utf8_lossy(&o.stderr));
    let (old, new) = out.lines().find_map(|l| l.strip_prefix("module ids: ")?.split_once(' ')).expect("the ids line");
    assert_eq!(old, new, "the on-demand module did not take the closed module's ID: the case is not reached");
}

// ------------------------------------------------------------------------------ locale state

// A thread created in an ended thread's mapping starts with its own locale
// state, never the ended thread's (its class-word table `wclass` included, D-X.203).

/// The first thread selects `C.UTF-8` with `uselocale` (its class words then name that locale's
/// tables: `wclass`, `view`, the ctype words) and ends; the second, created after the join with
/// the same attributes, reports its locale state.
const REUSE_PROG: &str = r#"
#define _GNU_SOURCE
#include <locale.h>
#include <pthread.h>
#include <stdio.h>
#include <wctype.h>
static pthread_t ids[2];
static int alpha[2], upper[2], global[2], cls[2];
static void *run(void *arg) {
  int k = (int)(long)arg;
  ids[k] = pthread_self();
  if (k == 0) {
    locale_t u = newlocale(LC_CTYPE_MASK, "C.UTF-8", (locale_t)0);
    if (!u || !uselocale(u)) return (void *)1;
  }
  global[k] = uselocale((locale_t)0) == LC_GLOBAL_LOCALE;
  alpha[k] = iswalpha(0xe9) != 0;
  cls[k] = iswctype(0x3b1, wctype("lower")) != 0;
  upper[k] = (int)towupper(0xe9);
  return 0;
}
int main(void) {
  for (long k = 0; k < 2; k++) {
    pthread_t t; void *r = 0;
    if (pthread_create(&t, 0, run, (void *)k) || pthread_join(t, &r) || r) return 2;
  }
  printf("reused %d\n", pthread_equal(ids[0], ids[1]) != 0);
  for (int k = 0; k < 2; k++)
    printf("thread %d: global %d alpha %d lower-alpha %d towupper %x\n", k, global[k], alpha[k], cls[k], upper[k]);
  return 0;
}
"#;

/// What both threads must report: the first in `C.UTF-8` (é a letter, its upper case É, α lower
/// case), the second in the global "C" locale with none of that.
const REUSE_WANT: [&str; 2] = ["thread 0: global 0 alpha 1 lower-alpha 1 towupper c9", "thread 1: global 1 alpha 0 lower-alpha 0 towupper e9"];

fn run_reuse(dir: &Path, link: &[&str]) -> String {
    std::fs::write(dir.join("locale_reuse.c"), REUSE_PROG).unwrap();
    let mut args = vec!["-O1", "locale_reuse.c", "-o", "locale_reuse"];
    args.extend(link);
    let o = Command::new("cc").current_dir(dir).args(&args).output().expect("cc");
    assert!(o.status.success(), "cc {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    let o = Command::new(dir.join("locale_reuse")).output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    assert_eq!(o.status.code(), Some(0), "{out} {}", String::from_utf8_lossy(&o.stderr));
    out
}

fn reuse_scratch(what: &str) -> PathBuf {
    let d = crate::scratch::base().join(format!("{what}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// s22_1_c_1 (thread creation), s7_3_c_4 (`uselocale` sets the calling thread's locale only), D-5.5 (a new thread uses the global locale, whatever its
/// creator or the mapping's earlier thread used), D-5.11 (the class tests read `wclass` with no
/// further check, so a reused block must not carry the ended thread's table): a thread made in
/// an ended thread's mapping reports the global locale, and `iswalpha`, `iswctype` and
/// `towupper` answer for it; the ended thread had selected `C.UTF-8`.
#[test]
fn a_thread_in_a_reused_mapping_starts_in_the_global_locale() {
    if skip_note::missing("cc") {
        skip_note::skipped("skipped: no C compiler; a reused thread block's locale state not checked");
        return;
    }
    let host = reuse_scratch("niji-block-reuse-host");
    let out = run_reuse(&host, &["-pthread"]);
    for w in REUSE_WANT {
        assert!(out.contains(w), "on the reference, want {w:?}: {out}");
    }
    let own = reuse_scratch("niji-block-reuse");
    let (ld, libc) = products::niji_link_script(&own);
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let out = run_reuse(&own, &["-nodefaultlibs", &interp, libc.to_str().unwrap(), "-lgcc"]);
    assert!(out.contains("reused 1"), "the second thread did not get the first one's mapping: the case is not reached: {out}");
    for w in REUSE_WANT {
        assert!(out.contains(w), "on libniji, want {w:?}: {out}");
    }
    let _ = std::fs::remove_dir_all(&host);
    let _ = std::fs::remove_dir_all(&own);
}

// ------------------------------------------------------------------------------ live-thread release & concurrent reuse

/// Persistent main and worker threads stay alive across `dlopen(static)` -> `dlclose(static)` ->
/// `dlopen(on-demand)` (and the reverse): unloading the static-surplus module must zero `dtv[id]`
/// on every live thread, `dlinfo(RTLD_DI_TLS_DATA)` must report NULL before first access to the
/// reused ID, first access must allocate a fresh on-demand block without touching TCB fields, and
/// `dlclose` plus thread exit must leave the thread's stack/TCB mapped and intact.
const PROG_LIVE_REUSE: &str = r#"#define _GNU_SOURCE
#include <dlfcn.h>
#include <link.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <unistd.h>

static unsigned long fs_word(unsigned long off) {
  unsigned long v;
  __asm__ volatile("movq %%fs:(%1), %0" : "=r"(v) : "r"(off));
  return v;
}

static pthread_barrier_t b_step;
static void *cur_handle;
static long *(*cur_get)(void);
static size_t cur_id;
static int worker_err;

static void *worker(void *arg) {
  (void)arg;
  unsigned long tp = fs_word(0), canary = fs_word(0x28), guard = fs_word(0x30);

  /* Phase 1: static-surplus module */
  pthread_barrier_wait(&b_step);
  long *a = cur_get();
  for (int i = 0; i < 8; i++) a[i] = 0x11110000L + i;
  pthread_barrier_wait(&b_step);

  /* Phase 2: after dlclose(static), before dlopen(demand) */
  pthread_barrier_wait(&b_step);
#ifdef CHECK_NIJI_DTV
  {
    unsigned long *dtv = (unsigned long *)fs_word(8);
    if (dtv[2 + cur_id - 1] != 0) { worker_err = 101; }
  }
#endif
  pthread_barrier_wait(&b_step);

  /* Phase 3: dynamic module reuses id */
  pthread_barrier_wait(&b_step);
  void *pre = (void *)1;
  if (dlinfo(cur_handle, RTLD_DI_TLS_DATA, &pre) != 0 || pre != NULL) { worker_err = 102; }
  long *b = cur_get();
  if (b == a || (unsigned long)b == tp) { worker_err = 103; }
  for (int i = 0; i < 8; i++) {
    if (b[i] != 0x4444 + i) { worker_err = 104; break; }
    b[i] = 0x22220000L + i;
  }
  pthread_barrier_wait(&b_step);
  for (int i = 0; i < 8; i++) {
    if (b[i] != 0x22220000L + i) { worker_err = 105; break; }
  }
  if (fs_word(0) != tp || fs_word(0x28) != canary || fs_word(0x30) != guard) { worker_err = 106; }
  pthread_barrier_wait(&b_step);

  /* Phase 4: after dlclose(demand), verify TCB intact */
  pthread_barrier_wait(&b_step);
  if (fs_word(0) != tp || fs_word(0x28) != canary || fs_word(0x30) != guard) { worker_err = 107; }
  pthread_barrier_wait(&b_step);

  /* Phase 5: reverse (dynamic -> dlclose -> static reuse) */
  pthread_barrier_wait(&b_step);
  long *b2 = cur_get();
  for (int i = 0; i < 8; i++) {
    if (b2[i] != 0x4444 + i) { worker_err = 108; break; }
    b2[i] = 0x33330000L + i;
  }
  pthread_barrier_wait(&b_step);
  pthread_barrier_wait(&b_step);
  long *a2 = cur_get();
  for (int i = 0; i < 8; i++) {
    if (a2[i] != 0) { worker_err = 109; break; }
    a2[i] = 0x55550000L + i;
  }
  if (fs_word(0) != tp || fs_word(0x28) != canary || fs_word(0x30) != guard) { worker_err = 110; }
  pthread_barrier_wait(&b_step);
  return 0;
}

int main(int argc, char **argv) {
  if (argc != 3) return 2;
  alarm(60);
  pthread_barrier_init(&b_step, 0, 2);
  pthread_t t;
  if (pthread_create(&t, 0, worker, 0)) return 3;

  unsigned long tp = fs_word(0), canary = fs_word(0x28), guard = fs_word(0x30);
  void *ha = dlopen(argv[1], RTLD_NOW);
  if (!ha) { fprintf(stderr, "dlopen static: %s\n", dlerror()); return 4; }
  size_t ida = 0, idb = 0;
  if (dlinfo(ha, RTLD_DI_TLS_MODID, &ida) || ida == 0) return 5;
  cur_handle = ha;
  cur_id = ida;
  cur_get = (long *(*)(void))dlsym(ha, "a_get");
  if (!cur_get) return 6;
  pthread_barrier_wait(&b_step);
  long *ma = cur_get();
  for (int i = 0; i < 8; i++) ma[i] = 0x77770000L + i;
  pthread_barrier_wait(&b_step);

  if (dlclose(ha)) return 7;
  pthread_barrier_wait(&b_step);
#ifdef CHECK_NIJI_DTV
  {
    unsigned long *dtv = (unsigned long *)fs_word(8);
    if (dtv[2 + ida - 1] != 0) { fprintf(stderr, "main dtv[%zu] not zeroed after static dlclose: %#lx\n", ida, dtv[2 + ida - 1]); return 8; }
  }
#endif
  pthread_barrier_wait(&b_step);

  void *hb = dlopen(argv[2], RTLD_NOW);
  if (!hb) { fprintf(stderr, "dlopen demand: %s\n", dlerror()); return 9; }
  if (dlinfo(hb, RTLD_DI_TLS_MODID, &idb) || idb == 0) return 10;
  cur_handle = hb;
  cur_id = idb;
  cur_get = (long *(*)(void))dlsym(hb, "b_get");
  if (!cur_get) return 11;
  pthread_barrier_wait(&b_step);
  void *pre = (void *)1;
  if (dlinfo(hb, RTLD_DI_TLS_DATA, &pre) != 0 || pre != NULL) return 12;
  long *mb = cur_get();
  if (mb == ma || (unsigned long)mb == tp) return 13;
  for (int i = 0; i < 8; i++) {
    if (mb[i] != 0x4444 + i) return 14;
    mb[i] = 0x88880000L + i;
  }
  pthread_barrier_wait(&b_step);
  for (int i = 0; i < 8; i++) if (mb[i] != 0x88880000L + i) return 15;
  pthread_barrier_wait(&b_step);

  if (dlclose(hb)) return 16;
  pthread_barrier_wait(&b_step);
  if (fs_word(0) != tp || fs_word(0x28) != canary || fs_word(0x30) != guard) return 17;
  pthread_barrier_wait(&b_step);

  hb = dlopen(argv[2], RTLD_NOW);
  if (!hb) return 18;
  cur_handle = hb;
  cur_get = (long *(*)(void))dlsym(hb, "b_get");
  if (!cur_get) return 19;
  pthread_barrier_wait(&b_step);
  pthread_barrier_wait(&b_step);
  if (dlclose(hb)) return 20;

  ha = dlopen(argv[1], RTLD_NOW);
  if (!ha) return 21;
  cur_handle = ha;
  cur_get = (long *(*)(void))dlsym(ha, "a_get");
  if (!cur_get) return 22;
  pthread_barrier_wait(&b_step);
  pthread_barrier_wait(&b_step);
  if (dlclose(ha)) return 23;

  if (pthread_join(t, 0)) return 24;
  pthread_barrier_destroy(&b_step);
  if (worker_err) { fprintf(stderr, "worker failed at check %d\n", worker_err); return worker_err; }
  printf("live reuse ids: %zu %zu\n", ida, idb);
  return 0;
}
"#;

/// s27_1_c_4, s27_3_c_0, s22_6_c_4: unloading a static-surplus TLS module clears `dtv[id]` on
/// already-live threads so a dynamic module reusing that ID allocates a fresh on-demand block
/// (and reports NULL to `dlinfo(RTLD_DI_TLS_DATA)` before first access) without corrupting TCB
/// fields or unmapping static/TCB memory, and the reverse transition works cleanly too.
#[test]
fn static_surplus_release_zeros_dtv_before_dynamic_reuse_in_live_thread() {
    if skip_note::missing("cc") {
        skip_note::skipped("skipped: no C compiler; live-thread static-surplus TLS release and reuse not checked");
        return;
    }
    let build = |dir: &Path, lib_link: &[&str], prog_link: &[&str], extra_def: &[&str]| -> PathBuf {
        for (name, src, model) in [("static", LIB_STATIC, "-ftls-model=initial-exec"), ("demand", LIB_ON_DEMAND, "-ftls-model=global-dynamic")] {
            std::fs::write(dir.join(format!("{name}.c")), src).unwrap();
            let (src, so) = (format!("{name}.c"), format!("lib{name}.so"));
            let mut args = vec!["-O1", "-fPIC", "-shared", model, &src, "-o", &so];
            args.extend(lib_link);
            cc(dir, &args);
        }
        std::fs::write(dir.join("live_reuse.c"), PROG_LIVE_REUSE).unwrap();
        let mut args = vec!["-O1", "live_reuse.c", "-o", "live_reuse"];
        args.extend(extra_def);
        args.extend(prog_link);
        cc(dir, &args);
        dir.join("live_reuse")
    };
    let host = Scratch::new("niji-tls-live-reuse-host");
    let exe = build(&host.0, &[], &["-pthread", "-ldl"], &[]);
    let o = Command::new(&exe).arg(host.0.join("libstatic.so")).arg(host.0.join("libdemand.so")).output().unwrap();
    assert_eq!(o.status.code(), Some(0), "on the reference: {} {}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));

    let own = Scratch::new("niji-tls-live-reuse");
    let (ld, libc) = products::niji_link_script(&own.0);
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let libc = libc.to_str().unwrap();
    let exe = build(&own.0, &["-nodefaultlibs", libc, "-lgcc"], &["-nodefaultlibs", &interp, libc, "-lgcc"], &["-DCHECK_NIJI_DTV=1"]);
    let o = Command::new(&exe).arg(own.0.join("libstatic.so")).arg(own.0.join("libdemand.so")).output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(0), "on libniji: {out} {}", String::from_utf8_lossy(&o.stderr));
    let (old, new) = out.lines().find_map(|l| l.strip_prefix("live reuse ids: ")?.split_once(' ')).expect("the ids line");
    assert_eq!(old, new, "the dynamic module did not reuse the closed static-surplus module's ID");
}

/// An on-demand TLS module with an 8 MiB `.tdata` image so `block_image` stays inside
/// `tls_slow` long enough to pause a thread deterministically with `SIGUSR1`.
const LIB_BIG_TDATA: &str = r#"__thread unsigned char big_data[8 * 1024 * 1024] = {
  [0] = 0x5a,
  [8 * 1024 * 1024 - 1] = 0xa5,
};
unsigned char *big_get(void) { return big_data; }
"#;

/// A plain shared library whose mapping lifetime probes whether `readers::read_section` is held.
const LIB_PROBE: &str = "int probe_fn(void) { return 42; }\n";

/// Pause a worker thread with `SIGUSR1` while it runs `tls_slow` -> `block_alloc` -> `block_image`
/// for `libbig.so`, close `libprobe.so` while the worker is paused, and verify `libprobe.so` stays
/// mapped until the worker leaves `tls_slow` (proving `tls_slow` + `.tdata` copy hold
/// `readers::read_section`) and is unmapped once the worker finishes.
const PROG_READ_SECTION: &str = r#"#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

static int mapped(void *a) {
  long pg = sysconf(_SC_PAGESIZE);
  return msync((void *)((unsigned long)a & -(unsigned long)pg), (size_t)pg, MS_ASYNC) == 0 || errno != ENOMEM;
}

static unsigned char *(*big_get)(void);
static int ready, start, in_call, paused, go_on;

static void pause_here(int s) {
  (void)s;
  __atomic_store_n(&paused, 1, __ATOMIC_SEQ_CST);
  while (!__atomic_load_n(&go_on, __ATOMIC_SEQ_CST)) __builtin_ia32_pause();
}

static void *worker(void *arg) {
  (void)arg;
  __atomic_store_n(&ready, 1, __ATOMIC_SEQ_CST);
  while (!__atomic_load_n(&start, __ATOMIC_SEQ_CST)) __builtin_ia32_pause();
  __atomic_store_n(&in_call, 1, __ATOMIC_SEQ_CST);
  unsigned char *p = big_get();
  __atomic_store_n(&in_call, 2, __ATOMIC_SEQ_CST);
  if (p[0] != 0x5a || p[8 * 1024 * 1024 - 1] != 0xa5) return (void *)1;
  return 0;
}

int main(int argc, char **argv) {
  if (argc != 3) return 2;
  alarm(60);
  struct sigaction sa = {0};
  sa.sa_handler = pause_here;
  sigemptyset(&sa.sa_mask);
  if (sigaction(SIGUSR1, &sa, 0) != 0) return 3;

  void *big = dlopen(argv[1], RTLD_NOW);
  if (!big) { fprintf(stderr, "dlopen big: %s\n", dlerror()); return 4; }
  big_get = (unsigned char *(*)(void))dlsym(big, "big_get");
  if (!big_get) return 5;

  long delay_us = 300;
  int hits = 0;
  for (int attempt = 0; attempt < 12; attempt++) {
    void *probe = dlopen(argv[2], RTLD_NOW);
    if (!probe) { fprintf(stderr, "dlopen probe: %s\n", dlerror()); return 6; }
    void *pfn = dlsym(probe, "probe_fn");
    if (!pfn || !mapped(pfn)) return 7;

    __atomic_store_n(&ready, 0, __ATOMIC_SEQ_CST);
    __atomic_store_n(&start, 0, __ATOMIC_SEQ_CST);
    __atomic_store_n(&in_call, 0, __ATOMIC_SEQ_CST);
    __atomic_store_n(&paused, 0, __ATOMIC_SEQ_CST);
    __atomic_store_n(&go_on, 0, __ATOMIC_SEQ_CST);

    pthread_t w;
    if (pthread_create(&w, 0, worker, 0) != 0) return 8;
    while (!__atomic_load_n(&ready, __ATOMIC_SEQ_CST)) __builtin_ia32_pause();
    __atomic_store_n(&start, 1, __ATOMIC_SEQ_CST);
    while (__atomic_load_n(&in_call, __ATOMIC_SEQ_CST) == 0) __builtin_ia32_pause();

    struct timespec ts = { 0, delay_us * 1000L };
    nanosleep(&ts, 0);
    if (__atomic_load_n(&in_call, __ATOMIC_SEQ_CST) == 1) {
      pthread_kill(w, SIGUSR1);
      while (!__atomic_load_n(&paused, __ATOMIC_SEQ_CST) && __atomic_load_n(&in_call, __ATOMIC_SEQ_CST) == 1)
        __builtin_ia32_pause();
    }
    int caught = __atomic_load_n(&paused, __ATOMIC_SEQ_CST) && __atomic_load_n(&in_call, __ATOMIC_SEQ_CST) == 1;
    int still = 0;
    if (caught) {
      if (dlclose(probe) != 0) return 9;
      still = mapped(pfn);
    }
    __atomic_store_n(&go_on, 1, __ATOMIC_SEQ_CST);
    void *res = 0;
    if (pthread_join(w, &res) != 0 || res != 0) return 10;

    if (!caught) {
      if (dlclose(probe) != 0) return 11;
      if (delay_us > 50) delay_us /= 2;
      continue;
    }
    /* Trigger reclaim now that the worker has exited tls_slow. */
    (void)dlopen(argv[2], RTLD_NOW | RTLD_NOLOAD);
    if (still) {
      if (mapped(pfn)) { fprintf(stderr, "probe stayed mapped after worker left tls_slow (read_section leaked)\n"); return 12; }
      hits++;
      break;
    }
    if (delay_us < 2000) delay_us += 200;
  }
  dlclose(big);
  if (hits == 0) {
    fprintf(stderr, "tls_slow did not hold readers::read_section during block_alloc .tdata copy\n");
    return 13;
  }
  puts("read_section held: ok");
  return 0;
}
"#;

/// s27_3_c_0, s27_1_c_4 (no spec clause for internal grace period): `__tls_get_addr`'s slow path
/// (`tls_slow`) and its `.tdata` copy (`block_alloc`) execute inside `readers::read_section`,
/// preventing `dlclose` from unmapping `.tdata` until the copy finishes, and release the read
/// section on return.
#[test]
fn tls_slow_holds_read_section_during_tdata_copy() {
    if skip_note::missing("cc") {
        skip_note::skipped("skipped: no C compiler; tls_slow read_section protection not checked");
        return;
    }
    let own = Scratch::new("niji-tls-read-section");
    let (ld, libc) = products::niji_link_script(&own.0);
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let libc = libc.to_str().unwrap();
    let lib_link = ["-nodefaultlibs", libc, "-lgcc"];
    let prog_link = ["-nodefaultlibs", &interp, libc, "-lgcc"];

    std::fs::write(own.0.join("big.c"), LIB_BIG_TDATA).unwrap();
    let mut args = vec!["-O1", "-fPIC", "-shared", "-ftls-model=global-dynamic", "big.c", "-o", "libbig.so"];
    args.extend(lib_link);
    cc(&own.0, &args);

    std::fs::write(own.0.join("probe.c"), LIB_PROBE).unwrap();
    let mut args = vec!["-O1", "-fPIC", "-shared", "probe.c", "-o", "libprobe.so"];
    args.extend(lib_link);
    cc(&own.0, &args);

    std::fs::write(own.0.join("read_section_tls.c"), PROG_READ_SECTION).unwrap();
    let mut args = vec!["-O1", "read_section_tls.c", "-o", "read_section_tls"];
    args.extend(prog_link);
    cc(&own.0, &args);

    let o = Command::new(own.0.join("read_section_tls"))
        .arg(own.0.join("libbig.so"))
        .arg(own.0.join("libprobe.so"))
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(0), "on libniji: stdout={out} stderr={err}");
    assert!(out.contains("read_section held: ok"), "unexpected stdout: {out}");
}

/// Long-lived global-dynamic TLS library accessed continuously during concurrent dlopen/dlclose.
const LIB_KEEP: &str = r#"__thread long keep_v = 0x7777;
long *keep_get(void) { return &keep_v; }
"#;

/// Global-dynamic TLS library with 4 KiB `.tdata` + `.tbss`, opened and closed in a tight loop.
const LIB_DYN_CHURN: &str = r#"__thread unsigned char dyn_data[4096] = { [0] = 0x5a, [4095] = 0xa5 };
__thread long dyn_bss[16];
unsigned char *dyn_get(void) { return dyn_data; }
long *dyn_bss_get(void) { return dyn_bss; }
"#;

/// Static-surplus TLS library alternated with `LIB_DYN_CHURN` on the same reused module ID.
const LIB_STAT_CHURN: &str = r#"__attribute__((tls_model("initial-exec"))) __thread long stat_v[8] = { 0x3333, 0x3334 };
long *stat_get(void) { return stat_v; }
"#;

/// Concurrent stress: main alternates `dlopen`/`dlclose` of dynamic and static-surplus TLS
/// libraries across a reused module ID while reader threads continuously invoke `__tls_get_addr`
/// (hitting `tls_slow` on every generation bump), short-lived threads start and exit (exercising
/// `thread_tls_init` + `release_blocks`), and a `dl_iterate_phdr` thread walks concurrently.
const PROG_CONCURRENT_TLS: &str = r#"#define _GNU_SOURCE
#include <dlfcn.h>
#include <link.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <unistd.h>

static unsigned long fs_word(unsigned long off) {
  unsigned long v;
  __asm__ volatile("movq %%fs:(%1), %0" : "=r"(v) : "r"(off));
  return v;
}

static long *(*keep_get)(void);
static int done;
static int err_code;

static void *tls_reader(void *arg) {
  long id = (long)(intptr_t)arg;
  unsigned long tp = fs_word(0), canary = fs_word(0x28), guard = fs_word(0x30);
  long *p = keep_get();
  if (*p != 0x7777) { __atomic_store_n(&err_code, 1, __ATOMIC_SEQ_CST); return 0; }
  *p = 0x10000L + id;
  while (!__atomic_load_n(&done, __ATOMIC_ACQUIRE)) {
    long *q = keep_get();
    if (q != p || *q != 0x10000L + id) { __atomic_store_n(&err_code, 2, __ATOMIC_SEQ_CST); break; }
    if (fs_word(0) != tp || fs_word(0x28) != canary || fs_word(0x30) != guard) {
      __atomic_store_n(&err_code, 3, __ATOMIC_SEQ_CST);
      break;
    }
  }
  return 0;
}

static void *short_worker(void *arg) {
  long id = (long)(intptr_t)arg;
  unsigned long tp = fs_word(0), canary = fs_word(0x28), guard = fs_word(0x30);
  long *p = keep_get();
  if (*p != 0x7777) { __atomic_store_n(&err_code, 4, __ATOMIC_SEQ_CST); return 0; }
  *p = 0x20000L + id;
  if (*keep_get() != 0x20000L + id) { __atomic_store_n(&err_code, 5, __ATOMIC_SEQ_CST); }
  if (fs_word(0) != tp || fs_word(0x28) != canary || fs_word(0x30) != guard) {
    __atomic_store_n(&err_code, 6, __ATOMIC_SEQ_CST);
  }
  return 0;
}

static void *thread_churner(void *arg) {
  (void)arg;
  long n = 0;
  while (!__atomic_load_n(&done, __ATOMIC_ACQUIRE) && n < 200) {
    pthread_t t;
    if (pthread_create(&t, 0, short_worker, (void *)(intptr_t)n) != 0) {
      __atomic_store_n(&err_code, 7, __ATOMIC_SEQ_CST);
      break;
    }
    pthread_join(t, 0);
    n++;
  }
  return 0;
}

static int phdr_cb(struct dl_phdr_info *info, size_t size, void *data) {
  (void)size;
  (*(unsigned long *)data) += (unsigned long)info->dlpi_tls_modid;
  return 0;
}

static void *phdr_walker(void *arg) {
  (void)arg;
  unsigned long acc = 0;
  while (!__atomic_load_n(&done, __ATOMIC_ACQUIRE)) {
    dl_iterate_phdr(phdr_cb, &acc);
  }
  return (void *)(uintptr_t)acc;
}

int main(int argc, char **argv) {
  if (argc != 4) return 2;
  alarm(120);
  void *keep = dlopen(argv[1], RTLD_NOW);
  if (!keep) { fprintf(stderr, "dlopen keep: %s\n", dlerror()); return 10; }
  keep_get = (long *(*)(void))dlsym(keep, "keep_get");
  if (!keep_get || *keep_get() != 0x7777) return 11;

  pthread_t readers[4], churn, walker;
  for (int i = 0; i < 4; i++) {
    if (pthread_create(&readers[i], 0, tls_reader, (void *)(intptr_t)(i + 1)) != 0) return 12;
  }
  if (pthread_create(&churn, 0, thread_churner, 0) != 0) return 13;
  if (pthread_create(&walker, 0, phdr_walker, 0) != 0) return 14;

  unsigned long tp = fs_word(0), canary = fs_word(0x28), guard = fs_word(0x30);
  for (int r = 0; r < 200; r++) {
    void *hd = dlopen(argv[2], RTLD_NOW);
    if (!hd) { fprintf(stderr, "round %d dlopen dyn: %s\n", r, dlerror()); return 20; }
    unsigned char *(*dg)(void) = (unsigned char *(*)(void))dlsym(hd, "dyn_get");
    long *(*db)(void) = (long *(*)(void))dlsym(hd, "dyn_bss_get");
    if (!dg || !db) return 21;
    unsigned char *dp = dg();
    long *bp = db();
    if (dp[0] != 0x5a || dp[4095] != 0xa5 || bp[0] != 0 || bp[15] != 0) return 22;
    dp[1] = (unsigned char)(r & 0xff);
    bp[0] = r + 1;
    if (dlclose(hd) != 0) return 23;

    void *hs = dlopen(argv[3], RTLD_NOW);
    if (!hs) { fprintf(stderr, "round %d dlopen stat: %s\n", r, dlerror()); return 24; }
    long *(*sg)(void) = (long *(*)(void))dlsym(hs, "stat_get");
    if (!sg) return 25;
    long *sp = sg();
    if (sp[0] != 0x3333 || sp[1] != 0x3334 || sp[7] != 0) return 26;
    sp[7] = r + 1;
    if (dlclose(hs) != 0) return 27;

    if (fs_word(0) != tp || fs_word(0x28) != canary || fs_word(0x30) != guard) return 28;
    if (__atomic_load_n(&err_code, __ATOMIC_ACQUIRE) != 0) break;
  }

  __atomic_store_n(&done, 1, __ATOMIC_RELEASE);
  for (int i = 0; i < 4; i++) pthread_join(readers[i], 0);
  pthread_join(churn, 0);
  pthread_join(walker, 0);
  dlclose(keep);

  int e = __atomic_load_n(&err_code, __ATOMIC_ACQUIRE);
  if (e != 0) { fprintf(stderr, "concurrent worker failed with code %d\n", e); return 40 + e; }
  puts("concurrent tls reuse: ok");
  return 0;
}
"#;

/// s27_1_c_4, s27_3_c_0, s22_6_c_4: concurrent `dlopen`/`dlclose` alternating dynamic and
/// static-surplus TLS modules across reused module IDs while worker threads invoke
/// `__tls_get_addr`, spawn/exit threads, and call `dl_iterate_phdr` never observes torn
/// `THREAD_MODS` entries, corrupts TCB fields, or unmaps thread/TCB memory.
#[test]
fn concurrent_dlopen_dlclose_and_tls_get_addr_across_reused_module_ids() {
    if skip_note::missing("cc") {
        skip_note::skipped("skipped: no C compiler; concurrent dlopen/dlclose + __tls_get_addr stress not checked");
        return;
    }
    let build = |dir: &Path, lib_link: &[&str], prog_link: &[&str]| -> PathBuf {
        for (name, src, model) in [
            ("keep", LIB_KEEP, "-ftls-model=global-dynamic"),
            ("dyn", LIB_DYN_CHURN, "-ftls-model=global-dynamic"),
            ("stat", LIB_STAT_CHURN, "-ftls-model=initial-exec"),
        ] {
            std::fs::write(dir.join(format!("{name}.c")), src).unwrap();
            let (src, so) = (format!("{name}.c"), format!("lib{name}.so"));
            let mut args = vec!["-O1", "-fPIC", "-shared", model, &src, "-o", &so];
            args.extend(lib_link);
            cc(dir, &args);
        }
        std::fs::write(dir.join("conc_tls.c"), PROG_CONCURRENT_TLS).unwrap();
        let mut args = vec!["-O1", "conc_tls.c", "-o", "conc_tls"];
        args.extend(prog_link);
        cc(dir, &args);
        dir.join("conc_tls")
    };
    let host = Scratch::new("niji-tls-conc-host");
    let exe = build(&host.0, &[], &["-pthread", "-ldl"]);
    let o = Command::new(&exe)
        .arg(host.0.join("libkeep.so"))
        .arg(host.0.join("libdyn.so"))
        .arg(host.0.join("libstat.so"))
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "on the reference: {} {}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));

    let own = Scratch::new("niji-tls-conc");
    let (ld, libc) = products::niji_link_script(&own.0);
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let libc = libc.to_str().unwrap();
    let exe = build(&own.0, &["-nodefaultlibs", libc, "-lgcc"], &["-nodefaultlibs", &interp, libc, "-lgcc"]);
    let o = Command::new(&exe)
        .arg(own.0.join("libkeep.so"))
        .arg(own.0.join("libdyn.so"))
        .arg(own.0.join("libstat.so"))
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(0), "on libniji: {out} {}", String::from_utf8_lossy(&o.stderr));
    assert!(out.contains("concurrent tls reuse: ok"), "unexpected stdout: {out}");
}

/// Read the first four code bytes of every defined `STT_FUNC` symbol in `elf` whose name begins
/// with `prefix` (works on both relocatable `.o` files and linked ELF64 shared objects).
fn elf_func_prologues(elf: &[u8], prefix: &str) -> Vec<(String, [u8; 4])> {
    let u16_at = |at: usize| -> u16 {
        let b: [u8; 2] = elf.get(at..at.checked_add(2).unwrap()).unwrap().try_into().unwrap();
        u16::from_le_bytes(b)
    };
    let u32_at = |at: usize| -> u32 {
        let b: [u8; 4] = elf.get(at..at.checked_add(4).unwrap()).unwrap().try_into().unwrap();
        u32::from_le_bytes(b)
    };
    let u64_at = |at: usize| -> u64 {
        let b: [u8; 8] = elf.get(at..at.checked_add(8).unwrap()).unwrap().try_into().unwrap();
        u64::from_le_bytes(b)
    };
    assert!(elf.starts_with(b"\x7fELF\x02\x01"), "expected ELF64 little-endian object");
    let shoff = usize::try_from(u64_at(40)).unwrap();
    let shentsize = usize::from(u16_at(58));
    let shnum = usize::from(u16_at(60));
    let sh_at = |idx: usize| shoff.checked_add(idx.checked_mul(shentsize).unwrap()).unwrap();

    let mut out = Vec::new();
    for i in 0..shnum {
        let sh = sh_at(i);
        if u32_at(sh.checked_add(4).unwrap()) != 2 {
            continue; // not SHT_SYMTAB
        }
        let sym_off = usize::try_from(u64_at(sh.checked_add(24).unwrap())).unwrap();
        let sym_size = usize::try_from(u64_at(sh.checked_add(32).unwrap())).unwrap();
        let str_idx = usize::try_from(u32_at(sh.checked_add(40).unwrap())).unwrap();
        let sym_ent = usize::try_from(u64_at(sh.checked_add(56).unwrap())).unwrap();
        let str_sh = sh_at(str_idx);
        let str_off = usize::try_from(u64_at(str_sh.checked_add(24).unwrap())).unwrap();
        let str_size = usize::try_from(u64_at(str_sh.checked_add(32).unwrap())).unwrap();
        let strtab = elf.get(str_off..str_off.checked_add(str_size).unwrap()).unwrap();

        let count = sym_size.checked_div(sym_ent).unwrap();
        for s in 0..count {
            let e = sym_off.checked_add(s.checked_mul(sym_ent).unwrap()).unwrap();
            let st_name = usize::try_from(u32_at(e)).unwrap();
            let st_info = *elf.get(e.checked_add(4).unwrap()).unwrap();
            let st_shndx = usize::from(u16_at(e.checked_add(6).unwrap()));
            let st_value = u64_at(e.checked_add(8).unwrap());
            if st_info & 0xf != 2 || st_shndx == 0 || st_shndx >= shnum {
                continue; // not a defined STT_FUNC in a normal section
            }
            let raw = strtab.get(st_name..).unwrap();
            let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
            let name = core::str::from_utf8(raw.get(..end).unwrap()).unwrap_or("");
            if !name.starts_with(prefix) {
                continue;
            }
            let sec = sh_at(st_shndx);
            let sec_addr = u64_at(sec.checked_add(16).unwrap());
            let sec_off = usize::try_from(u64_at(sec.checked_add(24).unwrap())).unwrap();
            let rel = usize::try_from(st_value.checked_sub(sec_addr).unwrap()).unwrap();
            let off = sec_off.checked_add(rel).unwrap();
            let bytes: [u8; 4] = elf.get(off..off.checked_add(4).unwrap()).unwrap().try_into().unwrap();
            out.push((name.to_string(), bytes));
        }
    }
    out
}

/// no spec clause (x86-64 psABI / Intel CET IBT): every TLSDESC trampoline in `tlsdesc.S` is
/// entered via indirect `call *(%rax)` and must begin with `endbr64` (`f3 0f 1e fa`).
#[test]
fn tlsdesc_entry_points_begin_with_endbr64() {
    if skip_note::missing("cc") {
        skip_note::skipped("skipped: no C compiler; tlsdesc.S endbr64 check skipped");
        return;
    }
    let d = Scratch::new("niji-tlsdesc-endbr64");
    let obj = d.0.join("tlsdesc.o");
    let src = root().join("csys/src/machine/tlsdesc.S");
    cc(&d.0, &["-c", src.to_str().unwrap(), "-o", obj.to_str().unwrap()]);
    let bytes = std::fs::read(&obj).unwrap();
    let entries = elf_func_prologues(&bytes, "niji_machine_ld_tlsdesc_");
    const ENDBR64: [u8; 4] = [0xf3, 0x0f, 0x1e, 0xfa];
    for req in ["niji_machine_ld_tlsdesc_static", "niji_machine_ld_tlsdesc_dynamic", "niji_machine_ld_tlsdesc_ondemand"] {
        let got = entries.iter().find(|(n, _)| n == req).map(|(_, b)| *b);
        assert_eq!(got, Some(ENDBR64), "{req} in tlsdesc.o must begin with endbr64 (f3 0f 1e fa), got {got:02x?}");
    }
    for (name, got) in &entries {
        assert_eq!(*got, ENDBR64, "{name} in tlsdesc.o must begin with endbr64 (f3 0f 1e fa), got {got:02x?}");
    }
}

/// no spec clause (x86-64 psABI / Intel CET IBT): every TLSDESC trampoline symbol present in the
/// built `ld.so` and `libc.so.6` products begins with `endbr64` (`f3 0f 1e fa`).
#[test]
fn ld_so_tlsdesc_entries_begin_with_endbr64() {
    const ENDBR64: [u8; 4] = [0xf3, 0x0f, 0x1e, 0xfa];
    let ld_path = root().join("target/niji/ld-linux-x86-64.so.2");
    let libc_path = root().join("target/niji/libc.so.6");
    assert!(ld_path.exists() && libc_path.exists(), "the products are missing: run `cargo xtask so`");

    let ld_bytes = std::fs::read(&ld_path).unwrap();
    let ld_entries = elf_func_prologues(&ld_bytes, "niji_machine_ld_tlsdesc_");
    for req in ["niji_machine_ld_tlsdesc_static", "niji_machine_ld_tlsdesc_dynamic", "niji_machine_ld_tlsdesc_ondemand"] {
        let got = ld_entries.iter().find(|(n, _)| n == req).map(|(_, b)| *b);
        assert_eq!(got, Some(ENDBR64), "{req} in ld-linux-x86-64.so.2 must begin with endbr64, got {got:02x?}");
    }
    for (name, got) in &ld_entries {
        assert_eq!(*got, ENDBR64, "{name} in ld-linux-x86-64.so.2 must begin with endbr64, got {got:02x?}");
    }

    let libc_bytes = std::fs::read(&libc_path).unwrap();
    for (name, got) in elf_func_prologues(&libc_bytes, "niji_machine_ld_tlsdesc_") {
        assert_eq!(got, ENDBR64, "{name} in libc.so.6 must begin with endbr64, got {got:02x?}");
    }
}

/// Shared library compiled with `-mtls-dialect=gnu2` whose global-dynamic TLS block is allocated
/// on demand on first access in each thread via `niji_machine_ld_tlsdesc_ondemand` ->
/// `niji_machine_ld_tlsdesc_dynamic`.
const LIB_DESC_ONDEMAND: &str = r"#include <stdint.h>
__thread uint64_t ondemand_v[4] = {
  0x1122334455667788ULL, 0x2233445566778899ULL,
  0x33445566778899aaULL, 0x445566778899aabbULL,
};
uint64_t *ondemand_get(void) { return ondemand_v; }
";

/// Calls `fn()` while holding distinct non-zero 256-bit patterns in `ymm0..ymm15` (pure AVX1) and
/// returns `fn()`'s result, writing the post-call `ymm0..ymm15` bytes into `out`.
const YMM_CALL_WRAPPER_S: &str = r#"	.text
	.globl call_keeping_ymm
	.type call_keeping_ymm, @function
	.p2align 4
call_keeping_ymm:
	endbr64
	pushq %rbp
	movq %rsp, %rbp
	pushq %rbx
	subq $8, %rsp
	movq %rdx, %rbx
	vmovdqu 0(%rsi), %ymm0
	vmovdqu 32(%rsi), %ymm1
	vmovdqu 64(%rsi), %ymm2
	vmovdqu 96(%rsi), %ymm3
	vmovdqu 128(%rsi), %ymm4
	vmovdqu 160(%rsi), %ymm5
	vmovdqu 192(%rsi), %ymm6
	vmovdqu 224(%rsi), %ymm7
	vmovdqu 256(%rsi), %ymm8
	vmovdqu 288(%rsi), %ymm9
	vmovdqu 320(%rsi), %ymm10
	vmovdqu 352(%rsi), %ymm11
	vmovdqu 384(%rsi), %ymm12
	vmovdqu 416(%rsi), %ymm13
	vmovdqu 448(%rsi), %ymm14
	vmovdqu 480(%rsi), %ymm15
	call *%rdi
	vmovdqu %ymm0, 0(%rbx)
	vmovdqu %ymm1, 32(%rbx)
	vmovdqu %ymm2, 64(%rbx)
	vmovdqu %ymm3, 96(%rbx)
	vmovdqu %ymm4, 128(%rbx)
	vmovdqu %ymm5, 160(%rbx)
	vmovdqu %ymm6, 192(%rbx)
	vmovdqu %ymm7, 224(%rbx)
	vmovdqu %ymm8, 256(%rbx)
	vmovdqu %ymm9, 288(%rbx)
	vmovdqu %ymm10, 320(%rbx)
	vmovdqu %ymm11, 352(%rbx)
	vmovdqu %ymm12, 384(%rbx)
	vmovdqu %ymm13, 416(%rbx)
	vmovdqu %ymm14, 448(%rbx)
	vmovdqu %ymm15, 480(%rbx)
	vzeroupper
	addq $8, %rsp
	popq %rbx
	popq %rbp
	ret
	.size call_keeping_ymm, .-call_keeping_ymm
	.section .note.GNU-stack,"",@progbits
"#;

const PROG_DESC_ONDEMAND_YMM: &str = r#"#define _GNU_SOURCE
#include <dlfcn.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

extern uint64_t *call_keeping_ymm(uint64_t *(*fn)(void), const void *in, void *out);

static uint64_t *(*get_fn)(void);
static int has_avx;

static int detect_avx(void) {
  uint32_t eax, ebx, ecx, edx;
  __asm__ volatile("cpuid" : "=a"(eax), "=b"(ebx), "=c"(ecx), "=d"(edx) : "a"(1), "c"(0));
  if ((ecx & ((1u << 27) | (1u << 28))) != ((1u << 27) | (1u << 28))) return 0;
  __asm__ volatile("xgetbv" : "=a"(eax), "=d"(edx) : "c"(0));
  return (eax & 0x6u) == 0x6u;
}

static int check_thread(uint64_t tag) {
  unsigned char in[16][32], out[16][32];
  for (int i = 0; i < 16; i++) {
    for (int j = 0; j < 32; j++) {
      in[i][j] = (unsigned char)((i * 19 + j * 7 + (int)tag + 1) | 1);
    }
  }
  uint64_t *p1;
  if (has_avx) {
    memset(out, 0, sizeof out);
    p1 = call_keeping_ymm(get_fn, in, out);
    if (memcmp(in, out, sizeof in) != 0) return 1;
  } else {
    p1 = get_fn();
  }
  if (p1[0] != 0x1122334455667788ULL || p1[3] != 0x445566778899aabbULL) return 2;
  p1[0] = tag;

  uint64_t *p2;
  if (has_avx) {
    memset(out, 0, sizeof out);
    p2 = call_keeping_ymm(get_fn, in, out);
    if (memcmp(in, out, sizeof in) != 0) return 3;
  } else {
    p2 = get_fn();
  }
  if (p2 != p1 || p2[0] != tag) return 4;
  return 0;
}

static void *worker(void *arg) {
  return (void *)(intptr_t)check_thread((uint64_t)(uintptr_t)arg);
}

int main(int argc, char **argv) {
  if (argc != 2) return 10;
  has_avx = detect_avx();
  void *h = dlopen(argv[1], RTLD_NOW);
  if (!h) { fprintf(stderr, "dlopen: %s\n", dlerror()); return 11; }
  get_fn = (uint64_t *(*)(void))dlsym(h, "ondemand_get");
  if (!get_fn) return 12;
  int r = check_thread(0xaa01);
  if (r) return 20 + r;
  pthread_t t;
  void *wr = 0;
  if (pthread_create(&t, 0, worker, (void *)0xbb02) || pthread_join(t, &wr)) return 30;
  if (wr) return 40 + (int)(intptr_t)wr;
  if (dlclose(h)) return 50;
  puts("tlsdesc ondemand ymm: ok");
  return 0;
}
"#;

/// s22_6_c_4, s27_3_c_0 (no spec clause for AVX register preservation across TLSDESC): accessing
/// an on-demand `-mtls-dialect=gnu2` TLS block under libniji's `ld.so` on both the main thread and
/// a worker thread preserves `ymm0..ymm15` across both the first slow-path allocation and later
/// fast-path accesses.
#[test]
fn tlsdesc_ondemand_under_ldso_preserves_ymm_across_first_access() {
    if skip_note::missing("cc") || skip_note::missing("readelf") {
        skip_note::skipped("skipped: no C compiler or readelf; on-demand TLSDESC YMM preservation not checked");
        return;
    }
    let own = Scratch::new("niji-tlsdesc-ondemand-ymm");
    let (ld, libc) = products::niji_link_script(&own.0);
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let libc = libc.to_str().unwrap();

    std::fs::write(own.0.join("libdesc.c"), LIB_DESC_ONDEMAND).unwrap();
    let lib = own.0.join("libdesc_ondemand.so");
    cc(&own.0, &[
        "-O1", "-fPIC", "-shared", "-mtls-dialect=gnu2", "libdesc.c",
        "-o", lib.to_str().unwrap(), "-nodefaultlibs", libc, "-lgcc",
    ]);
    let rels = String::from_utf8_lossy(
        &Command::new("readelf").arg("-rW").arg(&lib).output().expect("readelf").stdout,
    ).into_owned();
    assert!(rels.contains("R_X86_64_TLSDESC"), "libdesc_ondemand.so must use R_X86_64_TLSDESC:\n{rels}");

    std::fs::write(own.0.join("ymm_wrap.S"), YMM_CALL_WRAPPER_S).unwrap();
    std::fs::write(own.0.join("prog.c"), PROG_DESC_ONDEMAND_YMM).unwrap();
    let exe = own.0.join("prog");
    cc(&own.0, &[
        "-O1", "prog.c", "ymm_wrap.S", "-o", exe.to_str().unwrap(),
        "-nodefaultlibs", &interp, libc, "-lgcc",
    ]);

    let o = Command::new(&exe).arg(&lib).output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(0), "on libniji: stdout={out} stderr={err}");
    assert!(out.contains("tlsdesc ondemand ymm: ok"), "unexpected stdout: {out}");
}
