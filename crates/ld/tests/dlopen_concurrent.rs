//! The loader's lock-free readers and `dlopen` from many threads, constructors and `fork` under
//! libniji's `ld.so` and `libc.so.6` (phase 14 DL-16c `DL-DLOPEN-CONCURRENT`, plan/ph14/dl-16-dlopen.md
//! §3, §4; spec/behaviour/dynlink.md `== phdr`, P-7, P-8, P-9; probe tools/probe/dl/readers). One C
//! program built against the products checks every behaviour itself and exits with the number of
//! the first check that failed (its text on standard error); `alarm` is only a hang guard (a
//! deadlock), never a verdict on speed. Needs `cargo xtask so` and a C compiler (else SKIP).
// ARCH(x86_64): the corpus is built with the host compiler for x86_64 and run under the x86_64 loader.
#![cfg(target_arch = "x86_64")]
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::Command;

use niji_ld::arch::{Arch, Native};
use niji_ld::elf::Elf;

fn target() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

/// The scratch directory, `ld.so`, `libc.so.6` without `DT_SONAME` and the start object, or `None`
/// with the reason printed (as crates/ld/tests/dlopen.rs).
fn setup(name: &str) -> Option<(PathBuf, PathBuf, PathBuf, PathBuf)> {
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
    let d = target().join(format!("ld-dlconc-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let d = std::fs::canonicalize(d).unwrap();
    let mut so = std::fs::read(lib.join("libc.so.6")).unwrap();
    let elf = Elf::parse::<Native>(&so).unwrap();
    let dynph = elf.find(niji_ld::elf::pt::DYNAMIC).unwrap();
    let (off, len) = (dynph.offset as usize, dynph.filesz as usize);
    let at = (off..off + len).step_by(16).find(|&o| so[o..o + 8] == 14u64.to_le_bytes()).expect("libc.so.6 has a DT_SONAME");
    so[at..at + 8].copy_from_slice(&0x6fff_fdf8u64.to_le_bytes());
    let libc = d.join("libc-dl.so");
    std::fs::write(&libc, &so).unwrap();
    Some((d, ld, libc, lib.join("niji-crt1.o")))
}

/// Build `out` from `src` (C, or C++ when `out` ends in `cxx`) with `flags` in `d`.
fn build(d: &Path, out: &str, src: &str, flags: &[&str]) -> PathBuf {
    let cxx = out.ends_with("cxx");
    let c = d.join(format!("{out}.{}", if cxx { "cc" } else { "c" }));
    std::fs::write(&c, src).unwrap();
    let o = d.join(out);
    let r = Command::new(if cxx { "c++" } else { "cc" }).args(["-O1", "-fno-stack-protector", "-fcf-protection=none"]).arg(&c).args(flags).arg("-o").arg(&o).output().unwrap();
    assert!(r.status.success(), "{out}: {}", String::from_utf8_lossy(&r.stderr));
    o
}

/// One helper source, built as several objects (`-DKIND=`, `-DK=`).
/// KIND 1 (`libpaK`): an IFUNC bound by its own relocation, so its resolver runs in pass 2; the
/// resolver records whether `dl_iterate_phdr` lists the object already, the constructor whether it
/// does then and what `_dl_find_object` says. KIND 2 (`libca`): the constructor corpus. KIND 3
/// (`libslow`): a constructor that waits on a pipe the program names. KIND 4 (`libplain*`): a
/// constructor that counts. KIND 5 (`libthrough`): calls back the program (the C++ case). KIND 6
/// (`libtls`): a `PT_TLS` object (initial-exec) whose constructor records the caller's address of
/// its variable. KIND 7 (`libdeptls`): the program's `DT_NEEDED` dependency with a `PT_TLS` segment
/// (initial-exec), returning its variable's address.
const LIB: &str = r#"#define _GNU_SOURCE
#include <dlfcn.h>
#include <link.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
extern int resolver_saw[16], ctor_saw[16], ctor_log[64], n_log, slow_in, slow_out;
extern char dir[];
static int listed_cb(struct dl_phdr_info *i, size_t s, void *d) { (void)s; return strstr(i->dlpi_name, (const char *)d) != NULL; }
#if KIND == 1
#define S2(x) #x
#define S(x) S2(x)
static int impl(void) { return K; }
static void *resolve(void) { resolver_saw[K] = 1 + dl_iterate_phdr(listed_cb, "/libpa" S(K) ".so"); return (void *)impl; }
int pa_fn(void) __attribute__((ifunc("resolve")));
int (*pa_ptr)(void) = pa_fn;
__attribute__((constructor)) static void c(void) {
    struct dl_find_object fo;
    int found = _dl_find_object((void *)impl, &fo) == 0 && (char *)fo.dlfo_map_start <= (char *)impl && (char *)impl < (char *)fo.dlfo_map_end && fo.dlfo_eh_frame && fo.dlfo_link_map;
    ctor_saw[K] = 1 + dl_iterate_phdr(listed_cb, "/libpa" S(K) ".so") + 2 * found + 4 * (pa_ptr() == K);
}
#elif KIND == 2
static void *reader(void *a) { (void)a; struct dl_find_object fo; return (void *)(long)(dl_iterate_phdr(listed_cb, "/libca.so") + 2 * (_dl_find_object((void *)reader, &fo) == 0)); }
__attribute__((constructor)) static void c(void) {
    char p[4200], buf[64];
    ctor_log[n_log++] = 20;
    char *m = malloc(100); if (m) { strcpy(m, "heap"); ctor_log[n_log++] = 21 + (strcmp(m, "heap") != 0); free(m); }
    if (snprintf(buf, sizeof buf, "ctor %d", 7) == 6 && fputs("", stdout) >= 0) ctor_log[n_log++] = 23;
    snprintf(p, sizeof p, "%s/libca.so", dir);
    if (dlopen(p, RTLD_NOW | RTLD_NOLOAD)) ctor_log[n_log++] = 24;
    snprintf(p, sizeof p, "%s/libplain1.so", dir);
    if (dlopen(p, RTLD_NOW)) ctor_log[n_log++] = 25;
    if (dl_iterate_phdr(listed_cb, "/libca.so")) ctor_log[n_log++] = 26;
    pthread_t t; void *r = 0;
    if (pthread_create(&t, 0, reader, 0) == 0 && pthread_join(t, &r) == 0 && (long)r == 3) ctor_log[n_log++] = 27;
    ctor_log[n_log++] = 29;
}
#elif KIND == 3
extern int slow_in, slow_out;
__attribute__((constructor)) static void c(void) { char b = 1; if (write(slow_in, &b, 1) != 1 || read(slow_out, &b, 1) != 1) abort(); }
#elif KIND == 4
__attribute__((constructor)) static void c(void) { ctor_log[n_log++] = 40 + K; }
#elif KIND == 5
extern void (*through_fn)(void (*)(void));
extern int through_calls;
void through(void (*f)(void)) { through_calls++; f(); __asm__ volatile("" ::: "memory"); through_calls++; }
__attribute__((constructor)) static void c(void) { through_fn = through; }
#elif KIND == 6
extern void *tls_addr;
/* initial-exec: placed in the static surplus (DL-16d) and reached without `__tls_get_addr`, which
   this -nostdlib object could only bind through a scope holding ld.so */
__attribute__((tls_model("initial-exec"))) __thread int tls_v = 6;
__attribute__((constructor)) static void c(void) { tls_addr = &tls_v; }
#elif KIND == 7
/* an initial dependency's TLS (initial-exec: a start-time module) */
__attribute__((tls_model("initial-exec"))) __thread int dep_tls = 7;
void *dep_tls_addr(void) { return &dep_tls; }
#elif KIND == 8
/* inner DSO opened re-entrantly from another DSO's Pass 2 IFUNC resolver */
int inner_val(void) { return 77; }
__attribute__((constructor)) static void c(void) { ctor_log[n_log++] = 80; }
#elif KIND == 9
/* DSO whose Pass 2 IFUNC resolvers re-entrantly call dlopen, dlsym, dladdr, failing dlopen, and self-dlopen */
extern void *reent_inner_handle;
extern int reent_inner_rc, reent_self_listed, reent_inner_listed, reent_dladdr_ok, reent_fail_null, reent_self_noload_null, reent_self_global_null;
static int impl1(void) { return 100 + reent_inner_rc; }
static int impl2(void) { return 200 + reent_inner_rc; }
static void *resolve1(void) {
    char p[4200];
    snprintf(p, sizeof p, "%s/libifunc_reent.so", dir);
    reent_self_noload_null = (dlopen(p, RTLD_NOW | RTLD_NOLOAD) == NULL);
    reent_self_global_null = (dlopen(p, RTLD_NOW | RTLD_GLOBAL) == NULL);
    snprintf(p, sizeof p, "%s/libinner.so", dir);
    void *h = dlopen(p, RTLD_NOW | RTLD_GLOBAL);
    reent_inner_handle = h;
    if (h) {
        int (*fn1)(void) = (int (*)(void))dlsym(h, "inner_val");
        int (*fn2)(void) = (int (*)(void))dlsym(RTLD_DEFAULT, "inner_val");
        if (fn1 && fn1 == fn2) reent_inner_rc = fn1();
        Dl_info info;
        if (fn1 && dladdr((void *)fn1, &info) != 0 && info.dli_fname && strstr(info.dli_fname, "/libinner.so"))
            reent_dladdr_ok = 1;
    }
    snprintf(p, sizeof p, "%s/libneedsgone.so", dir);
    reent_fail_null = (dlopen(p, RTLD_NOW) == NULL);
    reent_self_listed = dl_iterate_phdr(listed_cb, "/libifunc_reent.so");
    reent_inner_listed = dl_iterate_phdr(listed_cb, "/libinner.so");
    return (void *)impl1;
}
static void *resolve2(void) {
    return (void *)impl2;
}
int reent_fn(void) __attribute__((ifunc("resolve1")));
int reent_fn2(void) __attribute__((ifunc("resolve2")));
int (*reent_ptr)(void) = reent_fn;
int (*reent_ptr2)(void) = reent_fn2;
__attribute__((constructor)) static void c(void) { ctor_log[n_log++] = 90; }
#elif KIND == 10
/* normal DSO with both DT_INIT_ARRAY and DT_FINI_ARRAY for malformed-ELF mutation tests */
__attribute__((constructor)) static void c(void) { ctor_log[n_log++] = 100; }
__attribute__((destructor)) static void d(void) { ctor_log[n_log++] = 101; }
int good_arr_fn(void) { return 10; }
#elif KIND == 11
/* DSO whose Pass 2 IFUNC resolver pauses on slow_in/slow_out so another thread can fork() mid-Pass-2 */
static int slow_ifunc_impl(void) { return 111; }
static void *slow_ifunc_resolve(void) {
    if (slow_in >= 0) {
        char b = 1;
        if (write(slow_in, &b, 1) != 1 || read(slow_out, &b, 1) != 1) abort();
    }
    return (void *)slow_ifunc_impl;
}
int slow_ifunc_fn(void) __attribute__((ifunc("slow_ifunc_resolve")));
int (*slow_ifunc_ptr)(void) = slow_ifunc_fn;
#endif
"#;

/// The checking program: `prog DIR MODE` (MODE readers, concurrent or fork).
const PROG: &str = r#"#define _GNU_SOURCE
#include <dlfcn.h>
#include <link.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>
int resolver_saw[16], ctor_saw[16], ctor_log[64], n_log, slow_in, slow_out;
void *reent_inner_handle;
int reent_inner_rc, reent_self_listed, reent_inner_listed, reent_dladdr_ok, reent_fail_null, reent_self_noload_null, reent_self_global_null;
void *tls_addr;
char dir[4096];
#define FAIL(n, ...) do { fprintf(stderr, __VA_ARGS__); fputc('\n', stderr); return n; } while (0)
static const char *at(const char *f) { static char b[4][4200]; static int i; i = (i + 1) % 4; snprintf(b[i], sizeof b[i], "%s/%s", dir, f); return b[i]; }

struct walk { int n; unsigned long long adds, subs; const char *names[64]; int new_seen; };
static int walk_cb(struct dl_phdr_info *i, size_t s, void *d) {
    struct walk *w = d; (void)s;
    if (w->n < 64) w->names[w->n] = i->dlpi_name;
    w->n++; w->adds = i->dlpi_adds; w->subs = i->dlpi_subs;
    return 0;
}
static struct walk walk(void) { struct walk w; memset(&w, 0, sizeof w); dl_iterate_phdr(walk_cb, &w); return w; }
static int opening_cb(struct dl_phdr_info *i, size_t s, void *d) {
    struct walk *w = d; (void)s;
    if (w->n++ == 0) { w->adds = i->dlpi_adds; if (!dlopen(at("libplain2.so"), RTLD_NOW)) return -1; }
    if (strstr(i->dlpi_name, "/libplain2.so") && i->dlpi_adds == w->adds + 1) w->new_seen = 1;
    return 0;
}
static int in_main(void) { return 1; }
/* The program's own TLS and its dependency's: start-time modules listed before any dlopen'd one. */
__thread int prog_tls = 3;
extern void *dep_tls_addr(void);
struct tls_seen { size_t modid, prog_modid, dep_modid; void *data, *prog_data, *dep_data; };
/* Whether a PT_LOAD of the listed object holds `p` (start-time names are not paths: the
   program's is "", and the corpus's libc copy and libdeptls have no DT_SONAME). */
static int holds(const struct dl_phdr_info *i, const void *p) {
    for (int k = 0; k < i->dlpi_phnum; k++) {
        const ElfW(Phdr) *h = &i->dlpi_phdr[k];
        uintptr_t lo = i->dlpi_addr + h->p_vaddr;
        if (h->p_type == PT_LOAD && (uintptr_t)p >= lo && (uintptr_t)p - lo < h->p_memsz) return 1;
    }
    return 0;
}
static int tls_cb(struct dl_phdr_info *i, size_t s, void *d) {
    struct tls_seen *t = d; (void)s;
    if (holds(i, (void *)in_main)) { t->prog_modid = i->dlpi_tls_modid; t->prog_data = i->dlpi_tls_data; }
    if (holds(i, (void *)dep_tls_addr)) { t->dep_modid = i->dlpi_tls_modid; t->dep_data = i->dlpi_tls_data; }
    if (!strstr(i->dlpi_name, "/libtls.so")) return 0;
    t->modid = i->dlpi_tls_modid; t->data = i->dlpi_tls_data;
    return 1;
}

static int readers(void) {
    struct walk w = walk();
    if (w.n < 4 || strcmp(w.names[0], "") != 0 || strcmp(w.names[1], "linux-vdso.so.1") != 0) FAIL(10, "start walk: %d objects, first [%s] [%s]", w.n, w.n ? w.names[0] : "", w.n > 1 ? w.names[1] : "");
    if (w.adds != (unsigned long long)w.n || w.subs != 0) FAIL(11, "start counters adds %llu subs %llu for %d objects", w.adds, w.subs, w.n);
    struct dl_find_object fo;
    if (_dl_find_object((void *)in_main, &fo) != 0 || !fo.dlfo_eh_frame || (char *)fo.dlfo_map_start > (char *)in_main || (char *)in_main >= (char *)fo.dlfo_map_end) FAIL(12, "_dl_find_object of the program before any dlopen");
    if (_dl_find_object((void *)&fo, &fo) != -1) FAIL(13, "_dl_find_object of a stack address");
    /* IFUNC resolvers run in pass 2, before publication: the object is not listed yet; its
       constructor runs after publication: listed, found, relocated. */
    void *h = dlopen(at("libpa1.so"), RTLD_NOW);
    if (!h) FAIL(14, "dlopen libpa1: %s", dlerror());
    if (resolver_saw[1] != 1) FAIL(15, "libpa1's IFUNC resolver (pass 2) saw the object listed (%d): published before pass 2", resolver_saw[1]);
    if (ctor_saw[1] != 8) FAIL(16, "libpa1's constructor: listed+found+relocated code %d, want 8", ctor_saw[1]);
    struct walk w2 = walk();
    if (w2.n != w.n + 1 || strcmp(w2.names[w2.n - 1], at("libpa1.so")) != 0 || w2.adds != w.adds + 1 || w2.subs != 0) FAIL(17, "after dlopen: %d objects, last [%s], adds %llu subs %llu", w2.n, w2.names[w2.n - 1], w2.adds, w2.subs);
    if (_dl_find_object((void *)in_main, &fo) != 0 || fo.dlfo_link_map != dlopen(NULL, RTLD_NOW)) FAIL(18, "_dl_find_object of the program: link map is not the program's handle");
    struct link_map *lm = h;
    if (_dl_find_object((void *)(lm->l_addr + 0x1000), &fo) != 0 || fo.dlfo_link_map != h) FAIL(19, "_dl_find_object in libpa1: link map is not its handle");
    /* A failed dlopen that mapped one object moves both counters by one (dynlink.md == phdr). */
    if (dlopen(at("libneedsgone.so"), RTLD_NOW)) FAIL(20, "libneedsgone opened");
    struct walk w3 = walk();
    if (w3.n != w2.n || w3.adds != w2.adds + 1 || w3.subs != w2.subs + 1) FAIL(21, "failed dlopen: %d objects adds %llu subs %llu (before %d, %llu, %llu)", w3.n, w3.adds, w3.subs, w2.n, w2.adds, w2.subs);
    /* A callback calls dlopen: no lock is held, and the running walk visits the new object (R-2). */
    struct walk w4; memset(&w4, 0, sizeof w4);
    if (dl_iterate_phdr(opening_cb, &w4) != 0 || !w4.new_seen || w4.n != w3.n + 1) FAIL(22, "dlopen in a callback: rc, seen %d, walked %d of %d", w4.new_seen, w4.n, w3.n + 1);
    /* Constructors call malloc, stdio, dlopen (a new object; themselves with NOLOAD while
       initialising), dl_iterate_phdr, and start and join a thread that reads (lock-free). */
    n_log = 0;
    if (!dlopen(at("libca.so"), RTLD_NOW)) FAIL(23, "dlopen libca: %s", dlerror());
    static const int want[] = { 20, 21, 23, 24, 41, 25, 26, 27, 29 };
    if (n_log != 9 || memcmp(ctor_log, want, sizeof want) != 0) { for (int k = 0; k < n_log; k++) fprintf(stderr, " %d", ctor_log[k]); FAIL(24, " <- constructor corpus log (want 20 21 23 24 41 25 26 27 29)"); }
    /* A dlopen'd object with PT_TLS is listed with its module ID and this thread's block, the
       one its own code reaches (the module is given to every thread before publication). */
    if (!dlopen(at("libtls.so"), RTLD_NOW) || !tls_addr) FAIL(25, "dlopen libtls: %s", dlerror());
    struct tls_seen t = { 0, 0, 0, 0, 0, 0 };
    if (dl_iterate_phdr(tls_cb, &t) != 1 || t.modid == 0 || t.data != tls_addr || *(int *)t.data != 6) FAIL(26, "libtls listed with module %zu block %p, its variable at %p", t.modid, t.data, tls_addr);
    if (t.prog_modid == 0 || t.prog_modid == t.modid || t.prog_data != (void *)&prog_tls) FAIL(27, "the program listed with module %zu block %p, its variable at %p (libtls module %zu)", t.prog_modid, t.prog_data, (void *)&prog_tls, t.modid);
    if (t.dep_modid == 0 || t.dep_modid == t.modid || t.dep_modid == t.prog_modid || t.dep_data != dep_tls_addr() || *(int *)t.dep_data != 7) FAIL(28, "libdeptls listed with module %zu block %p, its variable at %p (program module %zu, libtls module %zu)", t.dep_modid, t.dep_data, dep_tls_addr(), t.prog_modid, t.modid);
    return 0;
}

/* A reader thread walks ITER times while the main thread opens eight objects: the listed count
   and the counters never go back, and every listed libpaK ran its pass-2 resolver already. */
#define ITER 20000
static int conc_rc;
static void *conc_reader(void *a) {
    (void)a; int last = 0; unsigned long long last_adds = 0;
    for (int it = 0; it < ITER; it++) {
        struct walk w = walk();
        if (w.n < last || w.adds < last_adds) { conc_rc = 31; return 0; }
        last = w.n; last_adds = w.adds;
        for (int k = 0; k < w.n && k < 64; k++) {
            const char *p = strstr(w.names[k], "/libpa");
            if (p && resolver_saw[p[6] - '0'] == 0) { conc_rc = 32; return 0; }
        }
        struct dl_find_object fo;
        if (_dl_find_object((void *)in_main, &fo) != 0) { conc_rc = 33; return 0; }
    }
    return 0;
}
static int concurrent(void) {
    pthread_t t;
    if (pthread_create(&t, 0, conc_reader, 0) != 0) FAIL(30, "pthread_create");
    for (int k = 2; k < 10; k++) { char n[32]; snprintf(n, sizeof n, "libpa%d.so", k); if (!dlopen(at(n), RTLD_NOW)) FAIL(34, "dlopen %s: %s", n, dlerror()); }
    pthread_join(t, 0);
    if (conc_rc) FAIL(conc_rc, "reader thread check %d failed", conc_rc);
    for (int k = 2; k < 10; k++) if (ctor_saw[k] != 8) FAIL(35, "libpa%d constructor code %d", k, ctor_saw[k]);
    return 0;
}

/* fork while another thread is inside a constructor (probe P-9): fork returns, and the child
   lists the object, finds it with RTLD_NOLOAD, looks a symbol up and opens a new one. A dlsym
   first releases both loader locks: the other thread's dlopen then proceeds (else the hang
   guard ends the run). */
static void *slow_opener(void *a) { (void)a; return dlopen(at("libslow.so"), RTLD_NOW); }
static int forking(void) {
    int in[2], out[2];
    if (pipe(in) || pipe(out)) FAIL(40, "pipe");
    slow_in = in[1]; slow_out = out[0];
    if (dlsym(RTLD_DEFAULT, "slow_in") != (void *)&slow_in) FAIL(47, "dlsym slow_in: %s", dlerror());
    pthread_t t; char b;
    if (pthread_create(&t, 0, slow_opener, 0) != 0) FAIL(41, "pthread_create");
    if (read(in[0], &b, 1) != 1) FAIL(42, "the slow constructor did not start");
    pid_t pid = fork();
    if (pid == 0) {
        alarm(60); /* a child does not inherit the parent's alarm: its own hang guard */
        struct walk w = walk(); int listed = 0;
        for (int k = 0; k < w.n && k < 64; k++) listed |= strstr(w.names[k], "/libslow.so") != NULL;
        n_log = 0;
        int ok = listed && dlopen(at("libslow.so"), RTLD_NOW | RTLD_NOLOAD) && dlsym(RTLD_DEFAULT, "slow_out") == (void *)&slow_out && dlopen(at("libplain3.so"), RTLD_NOW) && n_log == 1 && ctor_log[0] == 43;
        _exit(ok ? 0 : 1 + listed);
    }
    if (pid < 0) FAIL(43, "fork");
    int st = 0;
    if (waitpid(pid, &st, 0) != pid || !WIFEXITED(st) || WEXITSTATUS(st) != 0) FAIL(44, "the child could not use the loader (status %#x)", st);
    b = 1;
    if (write(out[1], &b, 1) != 1) FAIL(45, "release");
    void *h = 0;
    pthread_join(t, &h);
    if (!h) FAIL(46, "the slow dlopen failed");
    return 0;
}

static int reentrant_ifunc(void) {
    n_log = 0;
    void *h = dlopen(at("libifunc_reent.so"), RTLD_NOW);
    if (!h) FAIL(50, "dlopen libifunc_reent: %s", dlerror());
    if (!reent_inner_handle) FAIL(51, "nested dlopen(libinner) inside IFUNC resolver returned NULL");
    if (h == reent_inner_handle) FAIL(52, "outer and nested dlopen collided on the same handle/slot");
    if (reent_inner_rc != 77) FAIL(53, "dlsym(inner_val) inside IFUNC resolver gave %d, want 77", reent_inner_rc);
    if (!reent_dladdr_ok) FAIL(54, "dladdr on nested DSO inside IFUNC resolver failed");
    if (!reent_fail_null) FAIL(55, "nested failing dlopen inside IFUNC resolver did not return NULL");
    if (!reent_self_noload_null) FAIL(66, "in-flight self dlopen(RTLD_NOLOAD) unexpectedly matched");
    if (!reent_self_global_null) FAIL(67, "in-flight self dlopen(RTLD_NOW|RTLD_GLOBAL) unexpectedly matched");
    if (dlsym(RTLD_DEFAULT, "reent_ptr") != NULL) FAIL(68, "in-flight self dlopen(RTLD_GLOBAL) leaked outer DSO into global scope");
    if (reent_self_listed != 0) FAIL(56, "outer DSO was published before its IFUNC resolver finished");
    if (reent_inner_listed == 0) FAIL(57, "nested DSO was not published during outer IFUNC resolver");
    if (n_log != 2 || ctor_log[0] != 80 || ctor_log[1] != 90) FAIL(58, "ctor order: n=%d [%d, %d]", n_log, ctor_log[0], ctor_log[1]);
    int (**p1)(void) = (int (**)(void))dlsym(h, "reent_ptr");
    int (**p2)(void) = (int (**)(void))dlsym(h, "reent_ptr2");
    if (!p1 || !*p1 || (*p1)() != 177) FAIL(59, "reent_ptr returned %d, want 177", (p1 && *p1) ? (*p1)() : -1);
    if (!p2 || !*p2 || (*p2)() != 277) FAIL(60, "reent_ptr2 returned %d, want 277", (p2 && *p2) ? (*p2)() : -1);
    struct walk w = walk();
    int saw_outer = 0, saw_inner = 0;
    for (int k = 0; k < w.n && k < 64; k++) {
        if (strstr(w.names[k], "/libifunc_reent.so")) saw_outer = 1;
        if (strstr(w.names[k], "/libinner.so")) saw_inner = 1;
    }
    if (!saw_outer || !saw_inner) FAIL(61, "dl_iterate_phdr missing object: outer=%d inner=%d", saw_outer, saw_inner);
    /* Verify neither outer nor nested DSO was orphaned from the link_map l_next chain. */
    struct link_map *lm = (struct link_map *)dlopen(NULL, RTLD_NOW);
    int chain_outer = 0, chain_inner = 0;
    for (int steps = 0; lm && steps < 128; lm = lm->l_next, steps++) {
        if ((void *)lm == h) chain_outer = 1;
        if ((void *)lm == reent_inner_handle) chain_inner = 1;
    }
    if (!chain_outer || !chain_inner) FAIL(65, "link_map chain orphaned object: outer=%d inner=%d", chain_outer, chain_inner);
    if (dlclose(h) != 0) FAIL(62, "dlclose outer: %s", dlerror());
    int (*inner_fn)(void) = (int (*)(void))dlsym(reent_inner_handle, "inner_val");
    if (!inner_fn || inner_fn() != 77) FAIL(63, "inner DSO corrupted after closing outer");
    if (dlclose(reent_inner_handle) != 0) FAIL(64, "dlclose inner: %s", dlerror());
    return 0;
}

static void *slow_ifunc_opener(void *a) { (void)a; return dlopen(at("libslow_ifunc.so"), RTLD_NOW); }
static int fork_ifunc(void) {
    int in[2], out[2];
    if (pipe(in) || pipe(out)) FAIL(92, "pipe");
    slow_in = in[1]; slow_out = out[0];
    pthread_t t; char b;
    if (pthread_create(&t, 0, slow_ifunc_opener, 0) != 0) FAIL(93, "pthread_create");
    if (read(in[0], &b, 1) != 1) FAIL(94, "the slow IFUNC resolver did not start");
    pid_t pid = fork();
    if (pid == 0) {
        alarm(60);
        slow_in = -1;
        if (dlopen(at("libslow_ifunc.so"), RTLD_NOW | RTLD_NOLOAD) != NULL) _exit(11);
        void *h = dlopen(at("libslow_ifunc.so"), RTLD_NOW);
        if (!h) _exit(12);
        int (**p)(void) = (int (**)(void))dlsym(h, "slow_ifunc_ptr");
        if (!p || !*p || (*p)() != 111) _exit(13);
        if (dlclose(h) != 0) _exit(14);
        _exit(0);
    }
    if (pid < 0) FAIL(95, "fork");
    int st = 0;
    if (waitpid(pid, &st, 0) != pid || !WIFEXITED(st) || WEXITSTATUS(st) != 0) FAIL(96, "child failed after fork mid-Pass-2 (status %#x)", st);
    b = 1;
    if (write(out[1], &b, 1) != 1) FAIL(97, "release");
    void *h = 0;
    pthread_join(t, &h);
    if (!h) FAIL(98, "parent slow_ifunc dlopen failed");
    int (**p)(void) = (int (**)(void))dlsym(h, "slow_ifunc_ptr");
    if (!p || !*p || (*p)() != 111) FAIL(99, "parent slow_ifunc_ptr failed");
    if (dlclose(h) != 0) FAIL(100, "parent dlclose failed");
    return 0;
}

static int malformed_arrays(void) {
    static const char *const bad[] = {
        "libbad_init_unaligned.so",
        "libbad_init_outside.so",
        "libbad_init_huge.so",
        "libbad_fini_unaligned.so",
        "libbad_fini_outside.so",
        "libbad_fini_badsize.so",
    };
    n_log = 0;
    for (size_t i = 0; i < sizeof bad / sizeof bad[0]; i++) {
        dlerror();
        void *h = dlopen(at(bad[i]), RTLD_NOW);
        const char *e = dlerror();
        if (h != NULL) FAIL(70 + (int)i, "%s unexpectedly opened", bad[i]);
        if (!e || !strstr(e, "malformed ELF object")) FAIL(80 + (int)i, "%s unexpected error: %s", bad[i], e ? e : "(null)");
    }
    if (n_log != 0) FAIL(88, "malformed DSO ran a constructor/destructor (%d)", n_log);
    void *h = dlopen(at("libgood_arr.so"), RTLD_NOW);
    if (!h) FAIL(89, "valid libgood_arr.so failed after refusals: %s", dlerror());
    if (dlclose(h) != 0) FAIL(90, "dlclose libgood_arr.so: %s", dlerror());
    if (n_log != 2 || ctor_log[0] != 100 || ctor_log[1] != 101) FAIL(91, "libgood_arr ctor/dtor log %d [%d, %d]", n_log, ctor_log[0], ctor_log[1]);
    return 0;
}

int main(int argc, char **argv) {
    if (argc < 3) return 2;
    snprintf(dir, sizeof dir, "%s", argv[1]);
    alarm(120); /* hang guard only: a deadlock ends the run */
    if (!strcmp(argv[2], "readers")) return readers();
    if (!strcmp(argv[2], "concurrent")) return concurrent();
    if (!strcmp(argv[2], "fork")) return forking();
    if (!strcmp(argv[2], "reentrant_ifunc")) return reentrant_ifunc();
    if (!strcmp(argv[2], "fork_ifunc")) return fork_ifunc();
    if (!strcmp(argv[2], "malformed_arrays")) return malformed_arrays();
    return 3;
}
"#;

/// The C++ case: an exception thrown by the program's callback unwinds through a frame of a
/// `dlopen`'d C object (found by `_dl_find_object`) and is caught in the program, both destructors run.
const CXX: &str = r#"#include <dlfcn.h>
#include <stdio.h>
extern "C" { void (*through_fn)(void (*)(void)); int through_calls; int resolver_saw[16], ctor_saw[16], ctor_log[64], n_log, slow_in, slow_out; char dir[4096]; }
static int dtors;
struct D { ~D() { dtors++; } };
static void thrower() { D d; throw 42; }
int main(int argc, char **argv) {
    if (argc < 2) return 2;
    char p[4200];
    snprintf(p, sizeof p, "%s/libthrough.so", argv[1]);
    if (!dlopen(p, RTLD_NOW) || !through_fn) { fprintf(stderr, "dlopen libthrough: %s\n", dlerror()); return 3; }
    try { D outer; through_fn(thrower); } catch (int v) {
        if (v == 42 && dtors == 2 && through_calls == 1) return 0;
        fprintf(stderr, "caught %d, dtors %d, calls %d\n", v, dtors, through_calls);
        return 4;
    }
    fprintf(stderr, "not thrown\n");
    return 5;
}
"#;

/// Build the corpus in `d`: the helpers and the program.
fn corpus(d: &Path, ld: &Path, libc: &Path, crt1: &Path) -> PathBuf {
    let shared = ["-nostdlib", "-fPIC", "-shared", "-fexceptions"];
    let mut kinds: Vec<(String, String)> = (1..10).map(|k| (format!("libpa{k}.so"), format!("-DKIND=1 -DK={k}"))).collect();
    kinds.push(("libca.so".into(), "-DKIND=2".into()));
    kinds.push(("libslow.so".into(), "-DKIND=3".into()));
    for k in 1..4 {
        kinds.push((format!("libplain{k}.so"), format!("-DKIND=4 -DK={k}")));
    }
    kinds.push(("libthrough.so".into(), "-DKIND=5".into()));
    kinds.push(("libtls.so".into(), "-DKIND=6".into()));
    kinds.push(("libdeptls.so".into(), "-DKIND=7".into()));
    kinds.push(("libinner.so".into(), "-DKIND=8".into()));
    kinds.push(("libifunc_reent.so".into(), "-DKIND=9".into()));
    kinds.push(("libgood_arr.so".into(), "-DKIND=10".into()));
    kinds.push(("libslow_ifunc.so".into(), "-DKIND=11".into()));
    for (out, defs) in &kinds {
        let mut flags: Vec<&str> = shared.to_vec();
        flags.extend(defs.split(' '));
        build(d, out, LIB, &flags);
    }
    let dir = d.to_str().unwrap();
    build(d, "libGone.so", "int gone_fn(void) { return 1; }\n", &shared);
    build(d, "libneedsgone.so", "extern int gone_fn(void); int ng(void) { return gone_fn(); }\n", &["-nostdlib", "-fPIC", "-shared", "-Wl,--no-as-needed", &format!("-L{dir}"), "-l:libGone.so"]);
    std::fs::remove_file(d.join("libGone.so")).unwrap();
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    // libdeptls has no DT_SONAME: the program's DT_NEEDED names it by its path.
    let dep = d.join("libdeptls.so");
    build(d, "prog", PROG, &["-nostdlib", "-fPIE", "-pie", "-Wl,--export-dynamic", &interp, crt1.to_str().unwrap(), dep.to_str().unwrap(), libc.to_str().unwrap(), ld.to_str().unwrap(), "-lgcc"])
}

/// Run `prog DIR MODE` kernel-started and as `ld.so PROGRAM`; both must exit 0.
fn run(d: &Path, ld: &Path, prog: &Path, mode: &str) {
    use std::os::unix::process::ExitStatusExt;
    for (how, mut cmd) in [("kernel-started", Command::new(prog)), ("ld.so PROGRAM", { let mut c = Command::new(ld); c.arg(prog); c })] {
        let o = cmd.arg(d).arg(mode).output().unwrap();
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!((o.status.code(), o.status.signal()), (Some(0), None), "{how}: {mode} check {:?} failed; stderr: {err}", o.status.code());
    }
}

/// s27_1_c_8 (ruling #2607, plan §4, probes `== phdr` and R-1..R-4): `dl_iterate_phdr` lists the
/// program, the vDSO, its dependencies and each `dlopen`'d object in load order with the probed
/// counters (a failed open that mapped one object moves both); an object is published after pass 2
/// (its IFUNC resolver does not see it listed) and before its constructors (they do, and
/// `_dl_find_object` finds it with its link map); a callback may call `dlopen` and the running walk
/// visits the new object; constructors call malloc, stdio, `dlopen` (P-7) and start and join a
/// thread that reads; a `dlopen`'d `PT_TLS` object is listed with its module ID and the calling
/// thread's block (`dlpi_tls_modid`, `dlpi_tls_data`, DL-16d), the program's own TLS module and its
/// dependency's (start time) each with its own ID and block.
#[test]
fn s27_1_c_8_readers_see_published_objects_only() {
    let Some((d, ld, libc, crt1)) = setup("readers") else { return };
    let prog = corpus(&d, &ld, &libc, &crt1);
    run(&d, &ld, &prog, "readers");
    std::fs::remove_dir_all(&d).ok();
}

/// s27_1_c_8 (plan §4, D-27.1): a reader thread walks 20000 times (an iteration budget) while the
/// main thread opens eight objects: counts never go back and no listed object is half published.
#[test]
fn s27_1_c_8_concurrent_dlopen_and_walk() {
    let Some((d, ld, libc, crt1)) = setup("concurrent") else { return };
    let prog = corpus(&d, &ld, &libc, &crt1);
    run(&d, &ld, &prog, "concurrent");
    std::fs::remove_dir_all(&d).ok();
}

/// s27_1_c_1 (probe P-9, plan §4 lock order): `fork` while another thread runs a `dlopen`'d
/// constructor returns, and the child lists the object, finds it with `RTLD_NOLOAD`, finds a
/// symbol with `dlsym` and opens a new object whose constructor runs; a `dlsym` before the other
/// thread starts leaves neither loader lock held (DL-16b's `dlsym` under DL-16c's lock pair).
#[test]
fn s27_1_c_1_fork_during_dlopen_child_can_load() {
    let Some((d, ld, libc, crt1)) = setup("fork") else { return };
    let prog = corpus(&d, &ld, &libc, &crt1);
    run(&d, &ld, &prog, "fork");
    std::fs::remove_dir_all(&d).ok();
}

/// s27_1_c_8 (`_dl_find_object` for unwinders, plan §4): a C++ exception thrown by the program's
/// callback unwinds through a frame of a `dlopen`'d object and is caught in the program with both
/// destructors run (libgcc's unwinder linked statically, libsupc++ for the C++ runtime).
#[test]
fn s27_1_c_8_cxx_exception_through_dlopened_object() {
    let Some((d, ld, libc, crt1)) = setup("cxx") else { return };
    if !Command::new("c++").arg("--version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("SKIP: no system C++ compiler");
        return;
    }
    let file = |f: &str| String::from_utf8(Command::new("c++").arg(format!("-print-file-name={f}")).output().unwrap().stdout).unwrap().trim().to_owned();
    let (begin, end) = (file("crtbeginS.o"), file("crtendS.o"));
    build(&d, "libthrough.so", LIB, &["-nostdlib", "-fPIC", "-shared", "-fexceptions", "-DKIND=5"]);
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let prog = build(&d, "prog_cxx", CXX, &["-nostdlib", "-fPIE", "-pie", "-Wl,--export-dynamic", "-Wl,--eh-frame-hdr", &interp, crt1.to_str().unwrap(), &begin, libc.to_str().unwrap(), ld.to_str().unwrap(), "-Wl,-Bstatic", "-lsupc++", "-lgcc_eh", "-lgcc", "-Wl,-Bdynamic", libc.to_str().unwrap(), ld.to_str().unwrap(), &end]);
    use std::os::unix::process::ExitStatusExt;
    let o = Command::new(&prog).arg(&d).output().unwrap();
    assert_eq!((o.status.code(), o.status.signal()), (Some(0), None), "C++ throw through a dlopen'd object; stderr: {}", String::from_utf8_lossy(&o.stderr));
    std::fs::remove_dir_all(&d).ok();
}

/// Patch the first `PT_DYNAMIC` entry with `tag` in `so` to `new_val`.
fn mutate_dyn_val(so: &mut [u8], tag: u64, new_val: u64) {
    let elf = Elf::parse::<Native>(so).unwrap();
    let dynph = elf.find(niji_ld::elf::pt::DYNAMIC).unwrap();
    let (off, len) = (dynph.offset as usize, dynph.filesz as usize);
    let at = (off..off + len).step_by(16).find(|&o| so[o..o + 8] == tag.to_le_bytes()).expect("dynamic tag present");
    so[at + 8..at + 16].copy_from_slice(&new_val.to_le_bytes());
}

/// s27_1_c_1: a Pass 2 IFUNC resolver inside a `dlopen`'d DSO may re-entrantly call `dlopen`,
/// `dlsym`, `dladdr`, and `dl_iterate_phdr` (including a failing nested `dlopen`) without aliasing
/// loader state, overwriting the outer set's slots, or corrupting the link-map chain.
#[test]
fn s27_1_c_1_ifunc_resolver_reentrant_dlopen_and_dlsym() {
    let Some((d, ld, libc, crt1)) = setup("reent_ifunc") else { return };
    let prog = corpus(&d, &ld, &libc, &crt1);
    run(&d, &ld, &prog, "reentrant_ifunc");
    run(&d, &ld, &prog, "fork_ifunc");
    std::fs::remove_dir_all(&d).ok();
}

/// s27_1_f_0: `dlopen` rejects shared objects with unaligned, out-of-`PT_LOAD`, huge, or
/// non-8-byte-multiple `DT_INIT_ARRAY`/`DT_FINI_ARRAY` entries cleanly as malformed ELF objects
/// without UB or crashing.
#[test]
fn s27_1_f_0_malformed_init_fini_arrays_rejected() {
    let Some((d, ld, libc, crt1)) = setup("malformed_arr") else { return };
    let prog = corpus(&d, &ld, &libc, &crt1);
    let good = std::fs::read(d.join("libgood_arr.so")).unwrap();
    let elf = Elf::parse::<Native>(&good).unwrap();
    let dynm = elf.dynamic().unwrap().unwrap();
    let init_v = dynm.get(niji_ld::elf::dt::INIT_ARRAY).unwrap();
    let fini_v = dynm.get(niji_ld::elf::dt::FINI_ARRAY).unwrap();
    let cases: [(&str, u64, u64); 6] = [
        ("libbad_init_unaligned.so", niji_ld::elf::dt::INIT_ARRAY, init_v + 1),
        ("libbad_init_outside.so", niji_ld::elf::dt::INIT_ARRAY, 0x7fff_0000_0000),
        ("libbad_init_huge.so", niji_ld::elf::dt::INIT_ARRAYSZ, 0x8000_0000_0000_0000),
        ("libbad_fini_unaligned.so", niji_ld::elf::dt::FINI_ARRAY, fini_v + 1),
        ("libbad_fini_outside.so", niji_ld::elf::dt::FINI_ARRAY, 0x7fff_0000_0000),
        ("libbad_fini_badsize.so", niji_ld::elf::dt::FINI_ARRAYSZ, 12),
    ];
    for (name, tag, val) in cases {
        let mut copy = good.clone();
        mutate_dyn_val(&mut copy, tag, val);
        std::fs::write(d.join(name), &copy).unwrap();
    }
    run(&d, &ld, &prog, "malformed_arrays");
    std::fs::remove_dir_all(&d).ok();
}
