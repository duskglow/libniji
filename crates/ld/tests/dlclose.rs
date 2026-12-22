//! `dlclose` under libniji's `ld.so` and `libc.so.6` (phase 14 DL-17 `DL-DLCLOSE`, handoff/DL-DLCLOSE.md;
//! plan/ph14/design.md §7-§10, plan/ph14/dl-16-dlopen.md §1 and §4; spec/behaviour/dynlink.md `== close`,
//! `== order`, `== phdr`; probe tools/probe/dl/close). One C program built against the products checks
//! every behaviour itself and exits with the number of the first check that failed (its text on
//! standard error); `alarm` is only a hang guard (a deadlock), never a verdict on speed; loops have
//! iteration budgets. Needs `cargo xtask so` and a C compiler (else SKIP).
// ARCH(x86_64): the corpus is built with the host compiler for x86_64 and run under the x86_64 loader.
#![cfg(target_arch = "x86_64")]
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, clippy::expect_used, clippy::panic)]

#[path = "../../core/tests/support/scratch.rs"]
mod scratch;
use scratch::Scratch;
use std::path::{Path, PathBuf};
use std::process::Command;

use niji_ld::arch::{Arch, Native};
use niji_ld::elf::Elf;

fn target() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

/// The scratch directory, `ld.so`, `libc.so.6` without `DT_SONAME` and the start object, or `None`
/// with the reason printed (as crates/ld/tests/dlopen_concurrent.rs).
fn setup(name: &str) -> Option<(Scratch, PathBuf, PathBuf, PathBuf)> {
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
    let d = Scratch::dir_in(&std::fs::canonicalize(target()).unwrap(), &format!("ld-dlclose-{name}"));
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

/// Build `out` from `src` (C, or C++ when `out` ends in `cxx` or `cxx.so`) with `flags` in `d`.
fn build(d: &Path, out: &str, src: &str, flags: &[&str]) -> PathBuf {
    let cxx = out.ends_with("cxx") || out.ends_with("cxx.so");
    let c = d.join(format!("{out}.{}", if cxx { "cc" } else { "c" }));
    std::fs::write(&c, src).unwrap();
    let o = d.join(out);
    let r = Command::new(if cxx { "c++" } else { "cc" }).args(["-O1", "-fno-stack-protector", "-fcf-protection=none"]).arg(&c).args(flags).arg("-o").arg(&o).output().unwrap();
    assert!(r.status.success(), "{out}: {}", String::from_utf8_lossy(&r.stderr));
    o
}

/// One helper source, built as several `-nostdlib` objects (`-DKIND_<name>`). Each records its
/// destructor (`DT_FINI_ARRAY`) and `DT_FINI` in the program's event log (`ev`, exported).
const LIB: &str = r#"#include <dlfcn.h>
extern void ev(const char *);
extern char dir[];
extern int pctor, pdtor;
#define DTOR(t) __attribute__((destructor)) static void dtor(void) { ev("d" t); } void fini_hook(void) { ev("f" t); }
#ifdef KIND_A
DTOR("A") int a_fn(void) { return 1; }
#endif
#ifdef KIND_B
DTOR("B") int b_fn(void) { return 2; }
#endif
#ifdef KIND_C
DTOR("C") int c_fn(void) { return 3; }
#endif
#ifdef KIND_G
DTOR("G") int g_val = 42;
#endif
#ifdef KIND_U
DTOR("U") extern int g_val; int use_g(void) { return g_val; }
#endif
#ifdef KIND_N
DTOR("N") int n_fn(void) { return 4; }
#endif
#ifdef KIND_Y
DTOR("Y") int y_fn(void) { return 5; }
#endif
#ifdef KIND_X
static void *y;
static char path[4200];
__attribute__((constructor)) static void ctor(void) {
    int i = 0;
    for (const char *s = dir; *s; s++) path[i++] = *s;
    for (const char *s = "/libY.so"; *s; s++) path[i++] = *s;
    path[i] = 0;
    y = dlopen(path, RTLD_NOW);
}
__attribute__((destructor)) static void dtor(void) { ev(y ? "dX1" : "dX-noY"); ev(dlclose(y) == 0 ? "dX2" : "dX-fail"); }
void fini_hook(void) { ev("fX"); }
#endif
#ifdef KIND_T
__attribute__((tls_model("initial-exec"))) __thread int t_var = 7;
int *t_addr(void) { return &t_var; }
#endif
#ifdef KIND_T2
__attribute__((tls_model("initial-exec"))) __thread long t_var[4] = {11, 12, 13, 14};
long *t_addr(void) { return t_var; }
#endif
#ifdef KIND_T3
__attribute__((tls_model("initial-exec"))) __thread long t_var[16] = {21};
long *t_addr(void) { return t_var; }
#endif
#ifdef KIND_H
DTOR("H") int h_fn(void) { return 9; }
#endif
#ifdef KIND_I
DTOR("I") int i_fn(void) { return 10; }
#endif
#ifdef KIND_S
DTOR("S") int s_fn(void) { return 11; }
#endif
#ifdef KIND_V
DTOR("V") int v_fn(void) { return 13; }
#endif
#ifdef KIND_M
DTOR("M") int m_fn(void) { return 12; }
#endif
#ifdef KIND_R
int r_fn(void) { return 6; }
#endif
#ifdef KIND_K
extern void k_ctor(void);
__attribute__((constructor)) static void kc(void) { k_ctor(); }
#endif
#ifdef KIND_Q
void *q_open(void) { return dlopen("libZ.so", RTLD_NOW); }
#endif
#ifdef KIND_Z
int z_fn(void) { return 8; }
#endif
#ifdef KIND_P
__attribute__((constructor)) static void pc(void) { pctor++; }
__attribute__((destructor)) static void pd(void) { pdtor++; }
int p_fn(void) { return 7; }
#endif
"#;

/// The program: `prog DIR MODE` (`basic`, `concurrent`, `room`); exit 0 or the failed check's number.
const PROG: &str = r#"#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <link.h>
#include <pthread.h>
#include <sched.h>
#include <semaphore.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>
char dir[4096];
int pctor, pdtor;
static char evlog[4096];
/* `exit` mode: each event is also written to standard output at once (the exit's sequence). */
static int echo;
void ev(const char *s) { strcat(evlog, s); strcat(evlog, " "); if (echo) { write(1, s, strlen(s)); write(1, " ", 1); } }
__attribute__((destructor)) static void prog_dtor(void) { if (echo) ev("dP"); }
#define CHECK(n, c, ...) do { if (!(c)) { fprintf(stderr, "check %d: ", n); fprintf(stderr, __VA_ARGS__); fprintf(stderr, "\n"); exit(n); } } while (0)
static char pbuf[4200];
static const char *P(const char *n) { snprintf(pbuf, sizeof pbuf, "%s/%s", dir, n); return pbuf; }
static int loaded(const char *n) { void *h = dlopen(P(n), RTLD_NOW | RTLD_NOLOAD); if (h) dlclose(h); return h != NULL; }
static int mapped(void *a) { long pg = sysconf(_SC_PAGESIZE); return msync((void *)((unsigned long)a & -(unsigned long)pg), pg, MS_ASYNC) == 0 || errno != ENOMEM; }
struct cnt { int n; unsigned long long adds, subs; const char *want; size_t modid; void *close_first, *close; long sum; int seen; void *probe; int dl_before, dl_after; };
static int cb(struct dl_phdr_info *i, size_t s, void *d) {
    struct cnt *c = d; (void)s;
    c->n++; c->adds = i->dlpi_adds; c->subs = i->dlpi_subs;
    if (c->want && i->dlpi_name && strstr(i->dlpi_name, c->want)) {
        c->modid = i->dlpi_tls_modid;
        c->seen = 1;
        Dl_info di;
        if (c->probe) c->dl_before = dladdr(c->probe, &di);
        if (c->close_first) { dlclose(c->close_first); c->close_first = NULL; }
        if (c->close) { dlclose(c->close); c->close = NULL; }
        /* Unpublished at once, though still mapped while this walk is inside. */
        if (c->probe) c->dl_after = dladdr(c->probe, &di);
        /* Read the object's program headers after a dlclose in this callback: still mapped. */
        for (int k = 0; k < i->dlpi_phnum; k++) c->sum += i->dlpi_phdr[k].p_type + i->dlpi_phdr[k].p_memsz;
    }
    return 0;
}
static struct cnt walk(const char *want) { struct cnt c = {0}; c.want = want; dl_iterate_phdr(cb, &c); return c; }
static const char *err(void) { const char *e = dlerror(); return e ? e : "(none)"; }

static void basic(void) {
    struct cnt c0 = walk(NULL);
    /* s27_1_c_4: A needs B; one close unloads both, A's destructor then DT_FINI, then B's. */
    void *a = dlopen(P("libA.so"), RTLD_NOW);
    CHECK(1, a != NULL, "dlopen libA: %s", err());
    void *afn = dlsym(a, "a_fn");
    CHECK(2, walk(NULL).n == c0.n + 2, "A and B listed");
    evlog[0] = 0;
    CHECK(3, dlclose(a) == 0, "dlclose(A): %s", err());
    CHECK(4, strcmp(evlog, "dA fA dB fB ") == 0, "finalisers: %s", evlog);
    CHECK(5, !loaded("libA.so") && !loaded("libB.so"), "A or B still loaded");
    struct cnt c1 = walk(NULL);
    CHECK(6, c1.n == c0.n && c1.subs == c0.subs + 2 && c1.adds == c0.adds + 2, "counters n %d subs %llu adds %llu", c1.n, c1.subs, c1.adds);
    CHECK(7, afn && !mapped(afn), "A's text still mapped after dlclose");
    /* dladdr (DL-18) sees the unpublication: an address inside the unloaded object is in none. */
    Dl_info di;
    CHECK(40, dladdr(afn, &di) == 0, "dladdr of A's text after dlclose: %s", di.dli_fname);
    /* Invalid handles: -1 and a text, never a crash (D-27.32). */
    int local = 0;
    CHECK(8, dlclose(a) == -1 && strstr(err(), "invalid handle"), "double dlclose");
    CHECK(9, dlclose(NULL) == -1 && strstr(err(), "invalid handle"), "dlclose(NULL)");
    CHECK(10, dlclose(&local) == -1 && strstr(err(), "invalid handle"), "foreign handle");
    /* Counts: two opens need two closes. */
    a = dlopen(P("libA.so"), RTLD_NOW);
    CHECK(11, dlopen(P("libA.so"), RTLD_NOW) == a, "same handle");
    evlog[0] = 0;
    CHECK(12, dlclose(a) == 0 && loaded("libA.so") && evlog[0] == 0, "first of two closes unloaded: %s", evlog);
    CHECK(13, dlclose(a) == 0 && !loaded("libA.so") && strcmp(evlog, "dA fA dB fB ") == 0, "second close: %s", evlog);
    /* A shared dependency stays while another object needs it. */
    a = dlopen(P("libA.so"), RTLD_NOW);
    void *cc = dlopen(P("libC.so"), RTLD_NOW);
    afn = dlsym(a, "a_fn");
    void *cfn = dlsym(cc, "c_fn");
    evlog[0] = 0;
    CHECK(14, dlclose(a) == 0 && !loaded("libA.so") && loaded("libB.so") && strcmp(evlog, "dA fA ") == 0, "B with C open: %s", evlog);
    /* A left the chain between objects that stay: dladdr finds C after it, not A; dlinfo refuses
       A's handle. */
    CHECK(41, afn && dladdr(afn, &di) == 0, "dladdr of A's text with B and C loaded");
    CHECK(42, cfn && dladdr(cfn, &di) == 1 && di.dli_fname && strstr(di.dli_fname, "/libC.so") && di.dli_sname && strcmp(di.dli_sname, "c_fn") == 0, "dladdr of C's c_fn: %s", di.dli_fname);
    struct link_map *lm;
    CHECK(43, dlinfo(a, RTLD_DI_LINKMAP, &lm) == -1 && strstr(err(), "invalid handle"), "dlinfo of A's closed handle");
    evlog[0] = 0;
    CHECK(15, dlclose(cc) == 0 && !loaded("libB.so") && strcmp(evlog, "dC fC dB fB ") == 0, "C then B: %s", evlog);
    /* D-27.113: A and B unloaded while a later object (R) stays, so their records remain; reopening
       A loads B again: B's DT_SONAME never matches its unloaded record. */
    a = dlopen(P("libA.so"), RTLD_NOW);
    void *stay = dlopen(P("libR.so"), RTLD_NOW);
    CHECK(48, a && stay && dlclose(a) == 0 && !loaded("libB.so"), "A/B with R open: %s", err());
    void *a2 = dlopen(P("libA.so"), RTLD_NOW);
    CHECK(49, a2 && loaded("libB.so") && dlclose(a2) == 0 && dlclose(stay) == 0 && !loaded("libB.so") && !loaded("libR.so"), "B not loaded again under A: %s", err());
    /* C-3: a global definer bound by a later object stays until that object is closed. */
    void *g = dlopen(P("libG.so"), RTLD_NOW | RTLD_GLOBAL);
    void *u = dlopen(P("libU.so"), RTLD_NOW);
    CHECK(16, g && u, "G/U: %s", err());
    evlog[0] = 0;
    CHECK(17, dlclose(g) == 0 && loaded("libG.so") && evlog[0] == 0, "G unloaded under U: %s", evlog);
    int (*use_g)(void) = (int (*)(void))dlsym(u, "use_g");
    CHECK(18, use_g && use_g() == 42, "use_g");
    CHECK(19, dlclose(u) == 0 && !loaded("libU.so") && !loaded("libG.so") && strcmp(evlog, "dU fU dG fG ") == 0, "U then G: %s", evlog);
    /* RTLD_NODELETE: stays, no destructor. */
    void *n = dlopen(P("libN.so"), RTLD_NOW | RTLD_NODELETE);
    evlog[0] = 0;
    CHECK(20, dlclose(n) == 0 && loaded("libN.so") && evlog[0] == 0, "nodelete: %s", evlog);
    /* C-8: dlclose from a destructor. */
    void *x = dlopen(P("libX.so"), RTLD_NOW);
    CHECK(21, x && loaded("libY.so"), "X opened Y: %s", err());
    evlog[0] = 0;
    CHECK(22, dlclose(x) == 0 && !loaded("libX.so") && !loaded("libY.so"), "X/Y loaded after close");
    CHECK(23, strcmp(evlog, "dX1 dY fY dX2 fX ") == 0, "destructor's dlclose: %s", evlog);
    /* C-2, C-9: a success clears a pending text; the program's handle closes with 0. */
    dlopen(P("missing.so"), RTLD_NOW);
    void *self = dlopen(NULL, RTLD_NOW);
    dlopen(P("missing.so"), RTLD_NOW);
    CHECK(24, dlclose(self) == 0 && dlerror() == NULL, "program handle / pending text");
    /* TLS (C-4/C-5): the module ID comes back, the block is fresh; a freed place is reused. */
    void *t = dlopen(P("libT.so"), RTLD_NOW);
    CHECK(25, t != NULL, "libT: %s", err());
    size_t id1 = walk("libT.so").modid;
    int *(*ta)(void) = (int *(*)(void))dlsym(t, "t_addr");
    CHECK(26, id1 > 0 && *ta() == 7, "libT id %zu", id1);
    *ta() = 99;
    void *t2 = dlopen(P("libT2.so"), RTLD_NOW);
    size_t id2 = walk("libT2.so").modid;
    CHECK(27, t2 && id2 > 0 && id2 != id1, "libT2 id %zu", id2);
    CHECK(28, dlclose(t) == 0 && !loaded("libT.so"), "libT closed");
    void *t3 = dlopen(P("libT3.so"), RTLD_NOW);
    long *(*t3a)(void) = t3 ? (long *(*)(void))dlsym(t3, "t_addr") : NULL;
    CHECK(29, t3a && walk("libT3.so").modid == id1 && t3a()[0] == 21 && t3a()[15] == 0, "libT3 reuses id %zu: %zu", id1, walk("libT3.so").modid);
    long *(*t2a)(void) = (long *(*)(void))dlsym(t2, "t_addr");
    CHECK(30, t2a()[0] == 11 && t2a()[3] == 14, "libT2's block intact");
    CHECK(31, dlclose(t3) == 0 && dlclose(t2) == 0, "close T2/T3");
    t = dlopen(P("libT.so"), RTLD_NOW);
    ta = (int *(*)(void))dlsym(t, "t_addr");
    CHECK(32, walk("libT.so").modid == id1 && *ta() == 7, "re-open: id %zu value %d", walk("libT.so").modid, *ta());
    dlclose(t);
    /* A dl_iterate_phdr callback closes another object, then the object it is visiting, and reads
       the visited object's headers after: two unloads inside one walk, and the visited object stays
       mapped until the walk has left; a later call unmaps it. */
    void *r = dlopen(P("libR.so"), RTLD_NOW);
    void *rfn = dlsym(r, "r_fn");
    struct cnt c = {0};
    c.want = "libR.so";
    c.close_first = dlopen(P("libY.so"), RTLD_NOW);
    c.close = r;
    c.probe = rfn;
    dl_iterate_phdr(cb, &c);
    CHECK(33, c.seen && c.close_first == NULL && c.close == NULL && c.sum > 0, "callback close");
    CHECK(44, c.dl_before == 1 && c.dl_after == 0, "dladdr of R's text in the walk: %d before its dlclose, %d after", c.dl_before, c.dl_after);
    CHECK(34, !loaded("libR.so"), "R still loaded");
    dlopen(P("libR.so"), RTLD_NOW | RTLD_NOLOAD);
    CHECK(35, !mapped(rfn), "R never unmapped after the walk left");
    /* An unloaded object keeps its node (and its range) while a live one sits above it; a caller
       in an object mapped over that range later is still that object. sub/libQ.so, a copy of
       libQ.so (DT_RUNPATH $ORIGIN), opens libZ.so, which only sub/ holds. */
    void *j = dlopen(P("libQ.so"), RTLD_NOW);
    void *keep = dlopen(P("libG.so"), RTLD_NOW);
    void *jfn = j ? dlsym(j, "q_open") : NULL;
    CHECK(45, jfn && keep && dlclose(j) == 0 && !mapped(jfn), "libQ.so: %s", err());
    void *q = dlopen(P("sub/libQ.so"), RTLD_NOW);
    void *(*q_open)(void) = q ? (void *(*)(void))dlsym(q, "q_open") : NULL;
    if ((void *)q_open != jfn) fprintf(stderr, "note: sub/libQ.so is not mapped over the closed copy; check 46 is weaker\n");
    void *z = q_open ? q_open() : NULL;
    CHECK(46, z != NULL, "sub/libQ.so's dlopen(libZ.so) (its $ORIGIN): %s", err());
    CHECK(47, dlclose(z) == 0 && dlclose(q) == 0 && dlclose(keep) == 0, "close Z, Q, G: %s", err());
    /* Slot and arena reuse: more opens than the 512-object table. */
    for (int i = 0; i < 600; i++) {
        void *p = dlopen(P("libP.so"), RTLD_NOW);
        CHECK(36, p != NULL, "open %d: %s", i, err());
        CHECK(37, dlclose(p) == 0, "close %d", i);
    }
    CHECK(38, pctor == 600 && pdtor == 600, "ctors %d dtors %d", pctor, pdtor);
    CHECK(39, walk(NULL).n == c0.n + 1, "listed at the end: %d (N stays)", walk(NULL).n);
}

static volatile int done;
/* dladdr (DL-18) walks the chain while an object before the one it looks for leaves it: while A
   is open (`a_gen` odd, from before P's dlclose to before A's), a dladdr of A's a_fn finds A. */
static unsigned long a_gen;
static void *a_text;
static long dl_wrong = -1;
static void *reader(void *arg) {
    long k = 0, budget = (long)arg;
    while (!done && k < budget) {
        struct cnt c = {0};
        c.want = "libP";
        dl_iterate_phdr(cb, &c);
        void *f = dlsym(RTLD_DEFAULT, "p_fn");
        if (f) { struct dl_find_object o; _dl_find_object(f, &o); }
        unsigned long g = __atomic_load_n(&a_gen, __ATOMIC_SEQ_CST);
        if (g & 1) {
            Dl_info di;
            int r = dladdr(__atomic_load_n(&a_text, __ATOMIC_SEQ_CST), &di);
            if (__atomic_load_n(&a_gen, __ATOMIC_SEQ_CST) == g && !(r == 1 && di.dli_fname && strstr(di.dli_fname, "/libA.so")))
                __atomic_store_n(&dl_wrong, (long)g, __ATOMIC_SEQ_CST);
        }
        k++;
    }
    return NULL;
}
/* Only dladdr, of A's latest a_fn whether A is open or not: it reads A's tables while A's dlclose
   unloads it, and must be counted as a reader for them to stay mapped. */
static void *addr_reader(void *arg) {
    long k = 0, budget = (long)arg;
    while (!done && k < budget) {
        unsigned long g = __atomic_load_n(&a_gen, __ATOMIC_SEQ_CST);
        Dl_info di;
        int r = dladdr(__atomic_load_n(&a_text, __ATOMIC_SEQ_CST), &di);
        if ((g & 1) && __atomic_load_n(&a_gen, __ATOMIC_SEQ_CST) == g && !(r == 1 && di.dli_fname && strstr(di.dli_fname, "/libA.so")))
            __atomic_store_n(&dl_wrong, (long)g, __ATOMIC_SEQ_CST);
        k++;
    }
    return NULL;
}
/* The chain phase's reader: dladdr of A's latest a_fn, counting its calls. SIGUSR1 stops it where
   it stands, often inside dladdr's walk, until the main thread lets it go on (the handler touches
   plain atomics only). While `hold` is set it waits between calls, outside any walk (`held`). */
static int paused, go_on, hold = 1, held;
static long calls, wrong_calls;
static void pause_here(int s) {
    (void)s;
    __atomic_store_n(&paused, 1, __ATOMIC_SEQ_CST);
    while (!__atomic_load_n(&go_on, __ATOMIC_SEQ_CST)) __builtin_ia32_pause();
}
static void *pause_reader(void *arg) {
    (void)arg;
    while (!done) {
        if (__atomic_load_n(&hold, __ATOMIC_SEQ_CST)) {
            __atomic_store_n(&held, 1, __ATOMIC_SEQ_CST);
            while (__atomic_load_n(&hold, __ATOMIC_SEQ_CST) && !done) sched_yield();
            __atomic_store_n(&held, 0, __ATOMIC_SEQ_CST);
            continue;
        }
        unsigned long g = __atomic_load_n(&a_gen, __ATOMIC_SEQ_CST);
        Dl_info di;
        int r = dladdr(__atomic_load_n(&a_text, __ATOMIC_SEQ_CST), &di);
        if ((g & 1) && __atomic_load_n(&a_gen, __ATOMIC_SEQ_CST) == g && !(r == 1 && di.dli_fname && strstr(di.dli_fname, "/libA.so"))) {
            __atomic_store_n(&dl_wrong, (long)g, __ATOMIC_SEQ_CST);
            __atomic_add_fetch(&wrong_calls, 1, __ATOMIC_SEQ_CST);
        }
        __atomic_add_fetch(&calls, 1, __ATOMIC_SEQ_CST);
    }
    return NULL;
}

static void walkers(void) {
    pthread_t th[4];
    done = 0;
    for (int i = 0; i < 3; i++) CHECK(50, pthread_create(&th[i], NULL, reader, (void *)200000L) == 0, "pthread_create");
    CHECK(50, pthread_create(&th[3], NULL, addr_reader, (void *)20000000L) == 0, "pthread_create");
    for (int i = 0; i < 3000; i++) {
        evlog[0] = 0; /* A's and B's constructors and destructors log here (this thread only). */
        void *p = dlopen(P("libP.so"), RTLD_NOW | RTLD_GLOBAL);
        void *a = dlopen(P("libA.so"), RTLD_NOW);
        CHECK(51, p && a, "open %d: %s", i, err());
        __atomic_store_n(&a_text, dlsym(a, "a_fn"), __ATOMIC_SEQ_CST);
        __atomic_store_n(&a_gen, 2UL * (unsigned long)i + 1, __ATOMIC_SEQ_CST);
        int cp = dlclose(p);
        __atomic_store_n(&a_gen, 2UL * (unsigned long)i + 2, __ATOMIC_SEQ_CST);
        CHECK(52, cp == 0 && dlclose(a) == 0, "close %d", i);
    }
    done = 1;
    for (int i = 0; i < 4; i++) pthread_join(th[i], NULL);
    CHECK(53, !loaded("libP.so") && !loaded("libA.so"), "still loaded");
    CHECK(54, dl_wrong < 0, "dladdr missed open libA.so (generation %ld)", dl_wrong);
}

static void chain(void) {
    /* Objects leave the chain while dladdr stands on them: L0..L31 (copies of libR.so), then A
       after them. Each round, with A open, the reader is stopped (SIGUSR1) and all the Ls are
       closed; then it goes on. When it was stopped inside its counted walk, L0 is still mapped
       after its close (no reader may see it unmapped), and the reader, often standing on an L,
       must walk on to A (check 58). Rounds run until 100 of them stopped it inside (at most 3000):
       the walk over the Ls is most of a dladdr of A, so a stop on an L is all but certain. The
       reader runs only from after the opens until before A's close, held outside any walk
       otherwise: each round's last close then unmaps everything, so the retired objects and the
       table's top stay low and no close made while the reader is stopped has to wait for it
       (ruling #5651's wait at entry would wait for ever for a reader that waits for this thread). */
    pthread_t t;
    done = 0;
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = pause_here;
    CHECK(55, sigaction(SIGUSR1, &sa, NULL) == 0 && pthread_create(&t, NULL, pause_reader, NULL) == 0, "pthread_create");
    /* Stopped in its loop only, never in its start-up (which may hold a lock dlclose takes). */
    while (!__atomic_load_n(&held, __ATOMIC_SEQ_CST)) sched_yield();
    int inside = 0;
    unsigned long i = 0;
    for (; i < 3000 && inside < 100; i++) {
        void *l[32];
        char n[32];
        for (int k = 0; k < 32; k++) {
            snprintf(n, sizeof n, "libL%d.so", k);
            l[k] = dlopen(P(n), RTLD_NOW);
            CHECK(56, l[k] != NULL, "open %s: %s", n, err());
        }
        void *l0 = dlsym(l[0], "r_fn");
        void *a = dlopen(P("libA.so"), RTLD_NOW);
        CHECK(56, a != NULL && l0 != NULL, "open libA.so: %s", err());
        __atomic_store_n(&a_text, dlsym(a, "a_fn"), __ATOMIC_SEQ_CST);
        __atomic_store_n(&a_gen, 100000 + 2 * i + 1, __ATOMIC_SEQ_CST);
        long c0 = __atomic_load_n(&calls, __ATOMIC_SEQ_CST);
        __atomic_store_n(&hold, 0, __ATOMIC_SEQ_CST);
        while (__atomic_load_n(&calls, __ATOMIC_SEQ_CST) < c0 + 1) sched_yield();
        __atomic_store_n(&go_on, 0, __ATOMIC_SEQ_CST);
        __atomic_store_n(&paused, 0, __ATOMIC_SEQ_CST);
        CHECK(55, pthread_kill(t, SIGUSR1) == 0, "pthread_kill");
        while (!__atomic_load_n(&paused, __ATOMIC_SEQ_CST)) sched_yield();
        long c = __atomic_load_n(&calls, __ATOMIC_SEQ_CST);
        for (int k = 0; k < 32; k++) CHECK(57, dlclose(l[k]) == 0, "close L%d: %s", k, err());
        inside += mapped(l0);
        __atomic_store_n(&go_on, 1, __ATOMIC_SEQ_CST);
        /* The stopped call ends and one whole call more runs, both with A open. */
        while (__atomic_load_n(&calls, __ATOMIC_SEQ_CST) < c + 2) sched_yield();
        __atomic_store_n(&hold, 1, __ATOMIC_SEQ_CST);
        while (!__atomic_load_n(&held, __ATOMIC_SEQ_CST)) sched_yield();
        __atomic_store_n(&a_gen, 100000 + 2 * i + 2, __ATOMIC_SEQ_CST);
        CHECK(57, dlclose(a) == 0, "close libA.so: %s", err());
    }
    done = 1;
    pthread_join(t, NULL);
    CHECK(58, dl_wrong < 0, "dladdr stopped at an unlinked object before open libA.so in %ld calls (last generation %ld; %d of %lu rounds stopped it inside its walk)", wrong_calls, dl_wrong, inside, i);
    CHECK(59, inside >= 100, "a dladdr stopped inside its walk kept closed objects mapped in %d of %lu rounds", inside, i);
}

/* The stopped-reader chain phase first: its checks always run, whatever the racing walkers find. */
static void concurrent(void) {
    chain();
    walkers();
}

/* Ruling #5651: past a retired threshold (128 retired objects) dlopen and dlclose wait at entry
   for the readers to drain, never from inside a read section or a constructor. */
static int fill_n = -1, fill_close;
static char fill_err[256];
static int fill_cb(struct dl_phdr_info *i, size_t s, void *d) {
    (void)i; (void)s; (void)d;
    for (int k = 0; k < 600; k++) {
        void *p = dlopen(P("libP.so"), RTLD_NOW);
        if (!p) { fill_n = k; snprintf(fill_err, sizeof fill_err, "%s", err()); return 1; }
        if (dlclose(p) != 0) { fill_close = k + 1; return 1; }
    }
    fill_n = 600;
    return 1;
}
static sem_t in_cb, go;
static volatile int progress, released_at = -1;
static pid_t main_tid;
/* Whether the main thread has been seen asleep (state S) with its progress `p` frozen over 20
   polls: in these loops only a wait for a reader puts it to sleep. */
static int main_asleep(int p, int *last, int *still) {
    char path[64], buf[512];
    snprintf(path, sizeof path, "/proc/self/task/%d/stat", (int)main_tid);
    int fd = open(path, O_RDONLY);
    ssize_t n = fd >= 0 ? read(fd, buf, sizeof buf - 1) : -1;
    if (fd >= 0) close(fd);
    char st = 0;
    if (n > 0) { buf[n] = 0; char *e = strrchr(buf, ')'); if (e && e[1] && e[2]) st = e[2]; }
    if (p == *last && st == 'S') ++*still; else *still = 0;
    *last = p;
    return *still >= 20;
}
/* Stay inside the walk until the main thread is seen waiting, or has finished. */
static int watch_cb(struct dl_phdr_info *i, size_t s, void *d) {
    (void)i; (void)s; (void)d;
    int last = -1, still = 0;
    sem_post(&in_cb);
    while (progress < 600) {
        int p = progress;
        if (main_asleep(p, &last, &still)) { released_at = p; break; }
        sched_yield();
    }
    return 1;
}
/* A reader always inside some walk: it leaves its walk and enters the next when the main thread
   asks (every 10 pairs) or is seen waiting. */
static volatile int sw_req, entered = -1, cyc_stop, cyc_waits;
static int cyc_cb(struct dl_phdr_info *i, size_t s, void *d) {
    (void)i; (void)s; (void)d;
    int t = sw_req, last = -1, still = 0;
    entered = t;
    while (!cyc_stop && sw_req == t) {
        if (main_asleep(progress, &last, &still)) { cyc_waits++; break; }
        sched_yield();
    }
    return 1;
}
static void *cycler(void *a) { (void)a; while (!cyc_stop) dl_iterate_phdr(cyc_cb, NULL); return NULL; }
static void *watcher(void *a) { (void)a; dl_iterate_phdr(watch_cb, NULL); return NULL; }
static void *r_open;
static int k_pairs, k_fail;
/* libK's constructor (holding the loader's writer lock): lets the stalled reader call dlopen (it
   then blocks on that lock) and passes the threshold itself. */
void k_ctor(void) {
    sem_post(&go);
    for (int i = 0; i < 40; i++) {
        void *p = dlopen(P("libP.so"), RTLD_NOW);
        if (!p || dlclose(p) != 0) { k_fail = i + 1; return; }
        k_pairs++;
    }
}
static int stall_cb(struct dl_phdr_info *i, size_t s, void *d) {
    (void)i; (void)s; (void)d;
    char path[4200];
    snprintf(path, sizeof path, "%s/libR.so", dir);
    sem_post(&in_cb);
    while (sem_wait(&go) != 0) {}
    r_open = dlopen(path, RTLD_NOW);
    return 1;
}
static void *staller(void *a) { (void)a; dl_iterate_phdr(stall_cb, NULL); return NULL; }
static pid_t fork_pid = -1;
static int fork_cb(struct dl_phdr_info *i, size_t s, void *d) { (void)i; (void)s; (void)d; fork_pid = fork(); return 1; }

static void room(void) {
    /* A callback opening and closing: each close stays retired (its own thread is the reader), the
       threshold passes and its calls never wait on themselves; the 600 retired objects grow the
       object tables past their first 512 entries, and every pair succeeds. */
    dl_iterate_phdr(fill_cb, NULL);
    CHECK(60, fill_n == 600 && !fill_close, "callback opens: %d (%s; close failed at %d)", fill_n, fill_err, fill_close);
    void *p = dlopen(P("libP.so"), RTLD_NOW);
    CHECK(61, p && dlclose(p) == 0, "open after the walk: %s", err());
    /* A reader stalled inside a walk: the main thread's opens wait for it past the threshold
       instead of filling the table. */
    sem_init(&in_cb, 0, 0);
    sem_init(&go, 0, 0);
    main_tid = (pid_t)syscall(SYS_gettid);
    pthread_t th;
    CHECK(62, pthread_create(&th, NULL, watcher, NULL) == 0, "pthread_create");
    while (sem_wait(&in_cb) != 0) {}
    for (int i = 0; i < 600; i++) {
        void *q = dlopen(P("libP.so"), RTLD_NOW);
        CHECK(63, q && dlclose(q) == 0, "open %d behind a stalled reader: %s", i, err());
        progress = i + 1;
    }
    pthread_join(th, NULL);
    CHECK(64, released_at >= 100 && released_at <= 200, "waited after %d opens", released_at);
    /* A constructor (holding the writer lock) passes the threshold behind a stalled reader whose
       callback calls dlopen, which blocks on that lock: the constructor's calls must not wait. */
    CHECK(65, pthread_create(&th, NULL, staller, NULL) == 0, "pthread_create");
    while (sem_wait(&in_cb) != 0) {}
    /* fork from inside a walk while the other thread is stalled in its own: the child, alone, must
       neither wait for the gone reader nor lose its own count; 600 pairs after its walk ends. */
    dl_iterate_phdr(fork_cb, NULL);
    if (fork_pid == 0) {
        alarm(120);
        for (int i = 0; i < 600; i++) {
            void *q = dlopen(P("libP.so"), RTLD_NOW);
            if (!q || dlclose(q) != 0) _exit(1);
        }
        _exit(0);
    }
    int st = -1;
    CHECK(69, fork_pid > 0 && waitpid(fork_pid, &st, 0) == fork_pid && WIFEXITED(st) && WEXITSTATUS(st) == 0, "fork child: status %#x", st);
    for (int i = 0; i < 100; i++) {
        void *q = dlopen(P("libP.so"), RTLD_NOW);
        CHECK(66, q && dlclose(q) == 0, "open %d: %s", i, err());
    }
    void *k = dlopen(P("libK.so"), RTLD_NOW);
    CHECK(67, k && k_pairs == 40 && !k_fail, "constructor's opens: %d done, failed at %d: %s", k_pairs, k_fail, err());
    pthread_join(th, NULL);
    CHECK(68, r_open && dlclose(r_open) == 0 && dlclose(k) == 0, "the reader's dlopen: %s", err());
    /* A reader always inside some walk: each reclaim frees only the round before's objects while
       the newest stay at the top, and the freed slots below them are reused once past their grace
       period (D-27.74): the 600 pairs get few distinct handles, where with slots reused only from
       the top they climbed to three quarters of the table (384) and then waited. */
    progress = 0;
    static void *cyc_h[600];
    int cyc_distinct = 0;
    CHECK(70, pthread_create(&th, NULL, cycler, NULL) == 0, "pthread_create");
    for (int i = 0; i < 600; i++) {
        void *q = dlopen(P("libP.so"), RTLD_NOW);
        int seen = 0;
        for (int j = 0; j < cyc_distinct && !seen; j++) seen = cyc_h[j] == q;
        if (!seen) cyc_h[cyc_distinct++] = q;
        CHECK(71, q && dlclose(q) == 0, "open %d behind an ever-present reader: %s", i, err());
        progress = i + 1;
        if ((i + 1) % 10 == 0) { sw_req++; while (entered != sw_req) sched_yield(); }
    }
    cyc_stop = 1;
    pthread_join(th, NULL);
    CHECK(72, cyc_distinct <= 128, "freed slots behind an ever-present reader not reused: %d distinct handles in 600 opens (%d waits)", cyc_distinct, cyc_waits);
}

/* `exit SCENARIO`: open objects and return from main; the destructors at exit write the order. */
static void *open_kept(const char *n, int f) { void *h = dlopen(P(n), f); CHECK(80, h != NULL, "%s: %s", n, dlerror()); return h; }
static void exit_order(const char *s) {
    echo = 1;
    if (!strcmp(s, "indep")) { open_kept("libN.so", RTLD_NOW); open_kept("libY.so", RTLD_NOW | RTLD_NODELETE); open_kept("libG.so", RTLD_NOW); }
    else if (!strcmp(s, "dep")) { open_kept("libB.so", RTLD_NOW); open_kept("libN.so", RTLD_NOW); open_kept("libA.so", RTLD_NOW); }
    else if (!strcmp(s, "bind")) { open_kept("libG.so", RTLD_NOW | RTLD_GLOBAL); open_kept("libN.so", RTLD_NOW); open_kept("libU.so", RTLD_NOW); }
    else if (!strcmp(s, "cycle")) { open_kept("libN.so", RTLD_NOW); open_kept("libH.so", RTLD_NOW); open_kept("libY.so", RTLD_NOW); }
    else if (!strcmp(s, "start")) { open_kept("libN.so", RTLD_NOW); open_kept("libM.so", RTLD_NOW); open_kept("libY.so", RTLD_NOW); }
    else exit(2);
}

int main(int argc, char **argv) {
    if (argc < 3) return 2;
    alarm(300);
    strncpy(dir, argv[1], sizeof dir - 1);
    if (!strcmp(argv[2], "basic")) basic();
    else if (!strcmp(argv[2], "concurrent")) concurrent();
    else if (!strcmp(argv[2], "room")) room();
    else if (!strcmp(argv[2], "exit") && argc > 3) exit_order(argv[3]);
    else return 2;
    return 0;
}
"#;

/// The C++ plugin: a static object whose destructor counts, an exception thrown and caught inside
/// the plugin, an `atexit` handler registered with its DSO handle (run at `dlclose`) and a fork
/// handler (dropped at `dlclose`: a later `fork` must not call into the unmapped object).
const PLUGIN: &str = r#"#include <stddef.h>
extern "C" { extern int cxx_ctors, cxx_dtors, cxx_atexit, cxx_caught, cxx_forks; extern void *__dso_handle;
int __cxa_atexit(void (*)(void *), void *, void *); int __register_atfork(void (*)(void), void (*)(void), void (*)(void), void *); }
struct S { int v; S() : v(1) { cxx_ctors++; } ~S() { cxx_dtors++; } };
static S s;
static void at(void *) { cxx_atexit++; }
static void child() { cxx_forks++; }
static int thrower(int v) { if (v) throw v; return 0; }
extern "C" int plugin_run(int v) {
    __cxa_atexit(at, NULL, &__dso_handle);
    __register_atfork(NULL, NULL, child, &__dso_handle);
    try { thrower(v); } catch (int e) { cxx_caught += e; }
    return s.v;
}
"#;

const CXX_PROG: &str = r#"#include <dlfcn.h>
#include <stdio.h>
#include <sys/wait.h>
#include <unistd.h>
extern "C" { int cxx_ctors, cxx_dtors, cxx_atexit, cxx_caught, cxx_forks; }
int main(int argc, char **argv) {
    if (argc < 2) return 2;
    alarm(300);
    char p[4200];
    snprintf(p, sizeof p, "%s/libplugincxx.so", argv[1]);
    for (int i = 0; i < 300; i++) {
        void *h = dlopen(p, RTLD_NOW);
        if (!h) { fprintf(stderr, "dlopen %d: %s\n", i, dlerror()); return 3; }
        int (*run)(int) = (int (*)(int))dlsym(h, "plugin_run");
        if (!run || run(1) != 1) { fprintf(stderr, "plugin_run %d\n", i); return 4; }
        if (dlclose(h) != 0) { fprintf(stderr, "dlclose %d: %s\n", i, dlerror()); return 5; }
    }
    if (cxx_ctors != 300 || cxx_dtors != 300 || cxx_atexit != 300 || cxx_caught != 300) {
        fprintf(stderr, "ctors %d dtors %d atexit %d caught %d\n", cxx_ctors, cxx_dtors, cxx_atexit, cxx_caught);
        return 6;
    }
    pid_t c = fork();
    if (c == 0) _exit(cxx_forks == 0 ? 0 : 1);
    int st = 0;
    if (c < 0 || waitpid(c, &st, 0) != c || !WIFEXITED(st) || WEXITSTATUS(st) != 0) { fprintf(stderr, "fork after dlclose: %d\n", st); return 7; }
    return 0;
}
"#;

/// The `thread_local` destructor plugin (spec s1_2_c_6): what a C++ `thread_local` in a plugin
/// does, written in C. `tl_reg` registers a destructor with `dso` inside this object; `tl_reg_close`
/// registers one that re-opens this object (`RTLD_NOLOAD`), closes the handle it is given (the last
/// open) and the re-opened one, and only then reports, still running in this object. Its static
/// destructor reports `F`.
const TL_LIB: &str = r#"#include <dlfcn.h>
extern int __cxa_thread_atexit_impl(void (*)(void *), void *, void *);
extern void tl_event(const char *);
static int anchor;
static const char *self_path;
static void say(void *s) { tl_event((const char *)s); }
static void close_self(void *h) {
    void *again = dlopen(self_path, RTLD_NOW | RTLD_NOLOAD);
    int r = dlclose(h);
    if (again) r |= dlclose(again);
    tl_event(again && r == 0 ? "x " : "x-failed ");
}
__attribute__((destructor)) static void fin(void) { tl_event("F "); }
void tl_reg(const char *tag) { __cxa_thread_atexit_impl(say, (void *)tag, &anchor); }
void tl_reg_close(void *h, const char *path) { self_path = path; __cxa_thread_atexit_impl(close_self, h, &anchor); }
"#;

/// The program: `prog_tl DIR MODE`; exit 0 or the failed check's number; every event is also
/// written to standard output as it happens (the test compares the whole sequence). `exit`: the
/// main thread registers a destructor, closes the plugin and returns from `main`. `threads`: one
/// thread's destructor runs before the close; two threads with pending destructors outlive the
/// close; a child forked meanwhile registers its own and exits; a destructor closes the last open.
const TL_PROG: &str = r#"#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <pthread.h>
#include <semaphore.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>
static char dir[4096], evlog[4096], pbuf[4200];
void tl_event(const char *s) { strcat(evlog, s); if (write(1, s, strlen(s)) < 0) _exit(99); }
#define CHECK(n, c, ...) do { if (!(c)) { fprintf(stderr, "check %d: ", n); fprintf(stderr, __VA_ARGS__); fprintf(stderr, "\n"); exit(n); } } while (0)
static const char *P(const char *n) { snprintf(pbuf, sizeof pbuf, "%s/%s", dir, n); return pbuf; }
static int loaded(void) { void *h = dlopen(P("libtl.so"), RTLD_NOW | RTLD_NOLOAD); if (h) dlclose(h); return h != NULL; }
static int mapped(void *a) { long pg = sysconf(_SC_PAGESIZE); return msync((void *)((unsigned long)a & -(unsigned long)pg), pg, MS_ASYNC) == 0 || errno != ENOMEM; }
static void (*reg)(const char *);
static void (*reg_close)(void *, const char *);
static sem_t registered;
/* One release semaphore per held thread: a post wakes an unspecified waiter (POSIX sem_post),
   so a shared one could release `c` where the program waits for `b`. */
struct hold { const char *tag; sem_t go; };
static struct hold hold_b = { "b " }, hold_c = { "c " };
static void *one(void *tag) { reg(tag); return NULL; }
static void *held(void *p) { struct hold *x = p; reg(x->tag); sem_post(&registered); sem_wait(&x->go); return NULL; }
static void *closer(void *h) { reg_close(h, P("libtl.so")); return NULL; }
static void *open_tl(void) {
    void *h = dlopen(P("libtl.so"), RTLD_NOW);
    CHECK(1, h, "dlopen: %s", dlerror());
    reg = (void (*)(const char *))dlsym(h, "tl_reg");
    reg_close = (void (*)(void *, const char *))dlsym(h, "tl_reg_close");
    CHECK(2, reg && reg_close, "dlsym");
    return h;
}
int main(int argc, char **argv) {
    if (argc < 3) return 98;
    alarm(120);
    snprintf(dir, sizeof dir, "%s", argv[1]);
    void *h = open_tl();
    if (strcmp(argv[2], "exit") == 0) {
        reg("m ");
        CHECK(3, dlclose(h) == 0 && loaded() && evlog[0] == 0, "closed under a pending destructor: %s", evlog);
        return 0;
    }
    pthread_t t1, t2, t3, t4;
    sem_init(&registered, 0, 0);
    sem_init(&hold_b.go, 0, 0);
    sem_init(&hold_c.go, 0, 0);
    pthread_create(&t1, NULL, one, "a ");
    pthread_join(t1, NULL);
    pthread_create(&t2, NULL, held, &hold_b);
    pthread_create(&t3, NULL, held, &hold_c);
    sem_wait(&registered);
    sem_wait(&registered);
    CHECK(4, strcmp(evlog, "a ") == 0, "a thread's destructor before the close: %s", evlog);
    CHECK(5, dlclose(h) == 0 && loaded() && strcmp(evlog, "a ") == 0, "closed under two threads' destructors: %s", evlog);
    sem_post(&hold_b.go);
    pthread_join(t2, NULL);
    CHECK(6, loaded() && strcmp(evlog, "a b ") == 0, "unloaded under the third thread's destructor: %s", evlog);
    pid_t c = fork();
    if (c == 0) {
        CHECK(7, loaded(), "the fork child lost the pinned object");
        reg("k ");
        exit(0);
    }
    int st = 0;
    CHECK(8, c > 0 && waitpid(c, &st, 0) == c && WIFEXITED(st) && WEXITSTATUS(st) == 0, "fork child: %d", st);
    CHECK(9, loaded(), "the parent lost the object after the fork");
    sem_post(&hold_c.go);
    pthread_join(t3, NULL);
    CHECK(10, !loaded() && !mapped((void *)reg) && strcmp(evlog, "a b c F ") == 0, "after the last destructor: loaded %d mapped %d %s", loaded(), mapped((void *)reg), evlog);
    h = open_tl();
    pthread_create(&t4, NULL, closer, h);
    pthread_join(t4, NULL);
    CHECK(11, !loaded() && !mapped((void *)reg) && strcmp(evlog, "a b c F x F ") == 0, "a destructor that closes its object: loaded %d %s", loaded(), evlog);
    return 0;
}
"#;

/// Build the C corpus in `d`: the helpers and the program.
fn corpus(d: &Path, ld: &Path, libc: &Path, crt1: &Path) -> PathBuf {
    let dir = d.to_str().unwrap();
    let lib = |out: &str, kind: &str, extra: &[&str]| {
        let mut f = vec!["-nostdlib", "-fPIC", "-shared", "-Wl,-fini=fini_hook", kind];
        f.extend_from_slice(extra);
        build(d, out, LIB, &f);
    };
    let (ldir, rpath) = (format!("-L{dir}"), format!("-Wl,-rpath,{dir}"));
    // B names itself (DT_SONAME), so A's DT_NEEDED is matched by soname: reopening A after both
    // were unloaded must load B again, never match B's unloaded record (D-27.113).
    lib("libB.so", "-DKIND_B", &["-Wl,-soname,libB.so"]);
    lib("libA.so", "-DKIND_A", &["-Wl,--no-as-needed", &ldir, &rpath, "-l:libB.so"]);
    lib("libC.so", "-DKIND_C", &["-Wl,--no-as-needed", &ldir, &rpath, "-l:libB.so"]);
    for (out, kind) in [("libG.so", "-DKIND_G"), ("libU.so", "-DKIND_U"), ("libN.so", "-DKIND_N"), ("libY.so", "-DKIND_Y"), ("libX.so", "-DKIND_X")] {
        lib(out, kind, &[]);
    }
    for (out, kind) in [("libT.so", "-DKIND_T"), ("libT2.so", "-DKIND_T2"), ("libT3.so", "-DKIND_T3"), ("libR.so", "-DKIND_R"), ("libP.so", "-DKIND_P"), ("libK.so", "-DKIND_K")] {
        build(d, out, LIB, &["-nostdlib", "-fPIC", "-shared", kind]);
    }
    // libQ.so and its copy sub/libQ.so search their own directory (`$ORIGIN`); only sub/ has libZ.so.
    std::fs::create_dir_all(d.join("sub")).unwrap();
    build(d, "libQ.so", LIB, &["-nostdlib", "-fPIC", "-shared", "-DKIND_Q", "-Wl,--enable-new-dtags,-rpath,$ORIGIN"]);
    std::fs::copy(d.join("libQ.so"), d.join("sub/libQ.so")).unwrap();
    // 32 distinct objects (own inodes) for the concurrent mode's chain phase.
    for k in 0..32 {
        std::fs::copy(d.join("libR.so"), d.join(format!("libL{k}.so"))).unwrap();
    }
    build(d, "sub/libZ.so", LIB, &["-nostdlib", "-fPIC", "-shared", "-DKIND_Z"]);
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    build(d, "prog", PROG, &["-nostdlib", "-fPIE", "-pie", "-Wl,--export-dynamic", &interp, crt1.to_str().unwrap(), libc.to_str().unwrap(), ld.to_str().unwrap(), "-lgcc"])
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

/// s27_1_c_4 (probe `== close` C-1..C-9, `== order`, `== phdr`): `dlclose` unloads an object and the
/// dependencies nothing else holds (destructor, then `DT_FINI`, the dependent first), moves
/// `dlpi_subs` and unmaps; two opens need two closes; a shared dependency stays while another object
/// holds it; a global definer bound by a later object stays until that object closes; `RTLD_NODELETE`
/// stays; a destructor may call `dlclose`; NULL, a closed and a foreign handle give -1 and a text
/// (D-27.32); a success clears a pending text; the program's handle closes with 0; a
/// TLS module's ID is reused with a fresh block and its surplus place freed; a `dl_iterate_phdr`
/// callback that closes the object it visits can still read its headers, and the object is unmapped
/// after the walk; 600 open/close pairs reuse the 512-object table. `dladdr`/`dlinfo` (DL-18,
/// D-27.50 (3)) see the unpublication: an address inside an object `dlclose` unloaded is in no
/// object (also inside a walk that still keeps it mapped), a later object is still found, the
/// closed handle is refused; a caller in an object mapped over an unloaded one's range is that
/// object (its `$ORIGIN` finds the library it opens); a dependency matched by its `DT_SONAME` is
/// loaded again after an unload, not matched to its unloaded record (D-27.113).
#[test]
fn s27_1_c_4_dlclose_unloads_finalises_and_reclaims() {
    let Some((d, ld, libc, crt1)) = setup("basic") else { return };
    let prog = corpus(&d, &ld, &libc, &crt1);
    run(&d, &ld, &prog, "basic");
}

/// s27_1_c_8, s27_1_c_4 (D-27.1, plan §4): three reader threads walk `dl_iterate_phdr` (reading every
/// visited object's headers), `dlsym` and `_dl_find_object` while the main thread opens and closes
/// two objects 3000 times (iteration budgets): no reader faults and nothing stays loaded; a
/// `dladdr` of the second object while the first is closed finds it (D-27.50 (3)), and a fourth
/// thread calling only `dladdr` on it while it is closed never faults. Before that, per round, a `dladdr`
/// of an open object is stopped by a signal while 32 objects in front of it are closed: stopped
/// inside its walk it keeps them mapped and, standing on one of them, walks on and finds the open
/// object (rounds run until 100 stopped it inside, at most 3000).
#[test]
fn s27_1_c_4_dlclose_concurrent_with_readers() {
    let Some((d, ld, libc, crt1)) = setup("concurrent") else { return };
    let prog = corpus(&d, &ld, &libc, &crt1);
    run(&d, &ld, &prog, "concurrent");
}

/// s27_1_c_4, s27_1_c_8 (ruling #5651, the D-27 dlclose record's amendment): past 128 retired
/// objects, `dlopen`/`dlclose` wait at entry for the readers to drain. A `dl_iterate_phdr`
/// callback that opens and closes 600 times never waits on itself: the retired objects grow the
/// object tables past their first 512 entries (a handle in a later generation closes), and the
/// next call outside the walk reclaims everything. A reader stalled inside a walk makes the main thread's 600 open/close
/// pairs wait (seen asleep after 100..200 pairs) instead of filling the table. A constructor
/// (holding the writer lock) that passes the threshold while a stalled reader's callback is
/// blocked on that lock never waits (a deadlock otherwise; `alarm` is the hang guard). A child
/// forked from inside a walk while another thread is stalled in its own runs 600 pairs: the gone
/// thread's count is cleared and the child's own is kept until its walk ends. A reader that is
/// always inside some walk (it re-enters every 10 pairs) leaves holes below the newest retired
/// objects with few retired at a time: the holes are reused once past their grace period
/// (D-27.74), so all 600 pairs succeed with at most 128 distinct handles.
#[test]
fn s27_1_c_4_dlopen_waits_for_readers_only_outside_them() {
    let Some((d, ld, libc, crt1)) = setup("room") else { return };
    let prog = corpus(&d, &ld, &libc, &crt1);
    run(&d, &ld, &prog, "room");
}

/// s1_2_c_6 (D-27 thread_local destructor pin record): a `thread_local` destructor registered with
/// `dso` inside a `dlopen`ed object keeps that object loaded until it has run. `exit`: the main
/// thread's destructor, pending when its object is closed, runs at `exit` and only then the
/// object's static destructor (`m F`); the close left the object loaded and finalised nothing.
/// `threads`: a destructor that ran before the close pins nothing (`a`); two threads' pending
/// destructors keep the object through the close and the first thread's exit; a child forked
/// meanwhile still has it and runs its own pending destructor and then the static destructor at its
/// exit (`k F`); after the last destructor the object is finalised once and unmapped (no leak); a
/// destructor that re-opens and closes its own object (its last open) finishes running in it,
/// and the object is unloaded after it returned (`x F`).
#[test]
fn s1_2_c_6_thread_local_destructor_keeps_its_object_loaded() {
    let Some((d, ld, libc, crt1)) = setup("tldtor") else { return };
    build(&d, "libtl.so", TL_LIB, &["-nostdlib", "-fPIC", "-shared"]);
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let prog = build(&d, "prog_tl", TL_PROG, &["-nostdlib", "-fPIE", "-pie", "-Wl,--export-dynamic", &interp, crt1.to_str().unwrap(), libc.to_str().unwrap(), ld.to_str().unwrap(), "-lgcc"]);
    use std::os::unix::process::ExitStatusExt;
    for (mode, want) in [("exit", "m F "), ("threads", "a b k F c F x F ")] {
        for (how, mut cmd) in [("kernel-started", Command::new(&prog)), ("ld.so PROGRAM", { let mut c = Command::new(&ld); c.arg(&prog); c })] {
            let o = cmd.arg(&*d).arg(mode).output().unwrap();
            let (out, err) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
            assert_eq!((o.status.code(), o.status.signal(), out.as_ref()), (Some(0), None, want), "{how}: thread_local pin {mode}: stderr: {err}");
        }
    }
}

/// s27_1_c_4 (plan/ph14/design.md §9; dynlink.md `__cxa_finalize`, P2): a C++ plugin with a static
/// object, an exception thrown and caught inside it, an `atexit` handler and a fork handler, loaded
/// and unloaded 300 times: every static destructor and `atexit` handler runs at its `dlclose`, every
/// exception is caught, and a later `fork` calls no dropped fork handler (DL-ATFORK-FINALIZE).
#[test]
fn s27_1_c_4_cxx_plugin_load_unload_loop() {
    let Some((d, ld, libc, crt1)) = setup("cxx") else { return };
    if !Command::new("c++").arg("--version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("SKIP: no system C++ compiler");
        return;
    }
    let file = |f: &str| String::from_utf8(Command::new("c++").arg(format!("-print-file-name={f}")).output().unwrap().stdout).unwrap().trim().to_owned();
    let (begin, end) = (file("crtbeginS.o"), file("crtendS.o"));
    // libgcc_eh's unwinder symbols are hidden: the plugin carries its own copy (as `-static-libgcc`).
    build(&d, "libplugincxx.so", PLUGIN, &["-nostdlib", "-fPIC", "-shared", "-fexceptions", &begin, "-lgcc_eh", "-lgcc", &end]);
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    // The program throws nothing itself: `-u` pulls the C++ exception runtime the plugin needs out of
    // the static archives, and `--export-dynamic` lets the plugin bind to it.
    let rt = "-Wl,-u,_ZTIi,-u,__cxa_allocate_exception,-u,__cxa_free_exception,-u,__cxa_throw,-u,__cxa_begin_catch,-u,__cxa_end_catch,-u,__gxx_personality_v0";
    let prog = build(&d, "prog_cxx", CXX_PROG, &["-nostdlib", "-fPIE", "-pie", "-Wl,--export-dynamic", "-Wl,--eh-frame-hdr", rt, &interp, crt1.to_str().unwrap(), &begin, libc.to_str().unwrap(), ld.to_str().unwrap(), "-Wl,-Bstatic", "-lsupc++", "-lgcc_eh", "-lgcc", "-Wl,-Bdynamic", libc.to_str().unwrap(), ld.to_str().unwrap(), &end]);
    use std::os::unix::process::ExitStatusExt;
    for (how, mut cmd) in [("kernel-started", Command::new(&prog)), ("ld.so PROGRAM", { let mut c = Command::new(&ld); c.arg(&prog); c })] {
        let o = cmd.arg(&*d).output().unwrap();
        assert_eq!((o.status.code(), o.status.signal()), (Some(0), None), "{how}: C++ plugin loop; stderr: {}", String::from_utf8_lossy(&o.stderr));
    }
}

/// s1_1_c_6, s27_1_c_1 (probe `== exit-order` E1-E30, spec/behaviour/dynlink.md "Exit order of
/// `dlopen`ed objects"; story DL-EXIT-ORDER-PROBE): at exit the program's destructor runs first,
/// then the start-time and the `dlopen`ed objects still loaded as one sequence, the earliest loaded
/// first, each object after every object that needs it. `indep` (E1-E9): N, Y (`RTLD_NODELETE`), G
/// in load order. `dep` (E17): B opened before A, which needs it, runs after A; N keeps its place.
/// `bind` (E21): U bound `g_val` in G (`RTLD_GLOBAL`, no `DT_NEEDED`): U before G. `cycle` (E20,
/// libniji's rule, the decision record of DL-EXIT-ORDER-PROBE-2): the cycle H <-> I (initialised I,
/// H) runs as one group between N and Y, the last initialised (H) first. `start` (E24, E25): M,
/// opened between N and Y, needs the start-time object S (which needs the start-time V): N, M, S,
/// V, then Y.
#[test]
fn exit_runs_loaded_objects_as_one_sequence() {
    let Some((d, ld, libc, crt1)) = setup("exit") else { return };
    let prog = corpus(&d, &ld, &libc, &crt1);
    let dir = d.to_str().unwrap();
    let (ldir, rpath) = (format!("-L{dir}"), format!("-Wl,-rpath,{dir}"));
    let lib = |out: &str, kind: &str, extra: &[&str]| {
        let soname = format!("-Wl,-soname,{out}");
        let mut f = vec!["-nostdlib", "-fPIC", "-shared", "-Wl,-fini=fini_hook", kind, &soname, "-Wl,--no-as-needed", &ldir, &rpath];
        f.extend_from_slice(extra);
        build(&d, out, LIB, &f);
    };
    // The cycle: I first without its edge, then H needing I, then I again needing H.
    lib("libI.so", "-DKIND_I", &[]);
    lib("libH.so", "-DKIND_H", &["-l:libI.so"]);
    lib("libI.so", "-DKIND_I", &["-l:libH.so"]);
    // The start-time S and V and M carry no DT_SONAME and are named by path (the start's search
    // takes paths only in this build).
    let plain = |out: &str, kind: &str, needs: &[&Path]| {
        let mut f = vec!["-nostdlib", "-fPIC", "-shared", "-Wl,-fini=fini_hook", kind, "-Wl,--no-as-needed"];
        f.extend(needs.iter().map(|p| p.to_str().unwrap()));
        build(&d, out, LIB, &f)
    };
    let v = plain("libV.so", "-DKIND_V", &[]);
    let s = plain("libS.so", "-DKIND_S", &[&v]);
    plain("libM.so", "-DKIND_M", &[&s]);
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let with_s = build(&d, "prog_s", PROG, &["-nostdlib", "-fPIE", "-pie", "-Wl,--export-dynamic", &interp, crt1.to_str().unwrap(), "-Wl,--no-as-needed", s.to_str().unwrap(), libc.to_str().unwrap(), ld.to_str().unwrap(), "-lgcc"]);
    use std::os::unix::process::ExitStatusExt;
    for (p, scenario, want) in [
        (&prog, "indep", "dP dN fN dY fY dG fG "),
        (&prog, "dep", "dP dN fN dA fA dB fB "),
        (&prog, "bind", "dP dN fN dU fU dG fG "),
        (&prog, "cycle", "dP dN fN dH fH dI fI dY fY "),
        (&with_s, "start", "dP dN fN dM fM dS fS dV fV dY fY "),
    ] {
        for (how, mut cmd) in [("kernel-started", Command::new(p)), ("ld.so PROGRAM", { let mut c = Command::new(&ld); c.arg(p); c })] {
            let o = cmd.arg(&*d).arg("exit").arg(scenario).output().unwrap();
            let err = String::from_utf8_lossy(&o.stderr);
            assert_eq!((o.status.code(), o.status.signal()), (Some(0), None), "{how}: exit {scenario}; stderr: {err}");
            assert_eq!(String::from_utf8_lossy(&o.stdout), want, "{how}: exit order {scenario}");
        }
    }
}

const GIVEN_NAME_PROG: &str = r#"#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

static int fail(int code, const char *what, const char *err) {
    fprintf(stderr, "check %d (%s): %s\n", code, what, err ? err : "(none)");
    return code;
}

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    alarm(120);
    const char *dir = argv[1];
    char mod_path[4200], tmp_path[4200], tmp2_path[4200];
    snprintf(mod_path, sizeof mod_path, "%s/libmod.so", dir);
    snprintf(tmp_path, sizeof tmp_path, "%s/libtmp.so", dir);
    snprintf(tmp2_path, sizeof tmp2_path, "%s/libtmp2.so", dir);

    /* Case 1: mod pulls DF_1_NODELETE dependency `libnd9.so` (9-byte DT_NEEDED) and needs a
       versioned symbol from `libver9.so` (9-byte DT_VERNEED). Unloading mod unmaps its ELF file
       mapping while libnd9.so stays loaded; reloading mod runs check_versions_of comparing
       libnd9.so's stored given name against the 9-byte vn_file (issue #46). */
    void *m1 = dlopen(mod_path, RTLD_NOW);
    if (!m1) return fail(1, "dlopen mod pass 1", dlerror());
    /* Also open a throwaway object on top so closing both exercises reclaim's names_top shrink. */
    void *t1 = dlopen(tmp_path, RTLD_NOW);
    if (!t1) return fail(2, "dlopen tmp", dlerror());
    if (dlclose(m1) != 0) return fail(3, "dlclose mod pass 1", dlerror());
    if (dlclose(t1) != 0) return fail(4, "dlclose tmp", dlerror());

    /* Open another object so arena bytes past names_top would be overwritten if reclaim forgot
       libnd9.so's trailing given name. */
    void *t2 = dlopen(tmp2_path, RTLD_NOW);
    if (!t2) return fail(5, "dlopen tmp2", dlerror());

    /* Pass 2: reload mod — check_versions_of scans live objects including libnd9.so. */
    void *m2 = dlopen(mod_path, RTLD_NOW);
    if (!m2) return fail(6, "dlopen mod pass 2", dlerror());
    int (*fn)(void) = (int (*)(void))dlsym(m2, "mod_call");
    if (!fn || fn() != 42) return fail(7, "mod_call", dlerror());
    /* by_given lookup for the DT_SONAME-less surviving dependency must still match `libnd9.so`. */
    void *nd = dlopen("libnd9.so", RTLD_NOW | RTLD_NOLOAD);
    if (!nd) return fail(8, "noload libnd9.so", dlerror());
    if (dlclose(nd) != 0) return fail(9, "dlclose noload libnd9.so", dlerror());
    if (dlclose(m2) != 0) return fail(10, "dlclose mod pass 2", dlerror());
    if (dlclose(t2) != 0) return fail(11, "dlclose tmp2", dlerror());

    /* Case 2: caller-owned bare-name buffer (9 bytes) unmapped immediately after dlopen. */
    long pg = sysconf(_SC_PAGESIZE);
    char *pbuf = mmap(NULL, (size_t)pg, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (pbuf == MAP_FAILED) return fail(12, "mmap path", "failed");
    snprintf(pbuf, (size_t)pg, "libca9.so");
    void *hc = dlopen(pbuf, RTLD_NOW | RTLD_NODELETE);
    if (!hc) return fail(13, "dlopen caller buf", dlerror());
    if (munmap(pbuf, (size_t)pg) != 0) return fail(14, "munmap path", "failed");

    /* by_given and check_versions_of both compare 9-byte names against libca9.so's Obj::name. */
    void *hc2 = dlopen("libca9.so", RTLD_NOW | RTLD_NOLOAD);
    if (!hc2) return fail(15, "noload libca9.so", dlerror());
    if (dlclose(hc2) != 0) return fail(16, "dlclose noload libca9.so", dlerror());
    void *m3 = dlopen(mod_path, RTLD_NOW);
    if (!m3) return fail(17, "dlopen mod pass 3", dlerror());
    if (dlclose(m3) != 0) return fail(18, "dlclose mod pass 3", dlerror());
    if (dlclose(hc) != 0) return fail(19, "dlclose caller", dlerror());
    return 0;
}
"#;

/// s27_1_c_4 (issue #46): `Obj::name` of every `dlopen`ed object is copied into the loader's
/// never-moved name arena (not borrowed from the caller's path buffer or a requester's mapped ELF
/// file), and `reclaim` preserves it while the object is unfreed. Unloading a parent object
/// (`libmod.so`) whose `DF_1_NODELETE` dependency (`libnd9.so`) survives and then reloading the
/// parent with a 9-byte `DT_VERNEED` (`libver9.so`), or unmapping a caller's path buffer right
/// after `dlopen`, must never fault in `check_versions_of` or `by_given`.
#[test]
fn s27_1_c_4_dlopen_after_dlclose_keeps_given_names_mapped() {
    let Some((d, ld, libc, crt1)) = setup("given-names") else { return };
    let dir = d.to_str().unwrap();
    let (ldir, rpath) = (format!("-L{dir}"), format!("-Wl,-rpath,{dir}"));
    let ver_map = d.join("libver9.map");
    std::fs::write(&ver_map, "VER_1 { global: ver_sym; local: *; };\n").unwrap();
    let ver_arg = format!("-Wl,--version-script={}", ver_map.display());
    build(&d, "libver9.so", "int ver_sym(void) { return 40; }\n", &["-nostdlib", "-fPIC", "-shared", "-Wl,-soname,libver9.so", &ver_arg]);
    // No DT_SONAME and DF_1_NODELETE: survives libmod.so's dlclose; its 9-byte DT_NEEDED name
    // (`libnd9.so`) matches `libver9.so`'s length so check_versions_of compares the bytes.
    build(&d, "libnd9.so", "int nd_sym(void) { return 2; }\n", &["-nostdlib", "-fPIC", "-shared", "-Wl,-z,nodelete"]);
    build(&d, "libmod.so", "extern int ver_sym(void); extern int nd_sym(void); int mod_call(void) { return ver_sym() + nd_sym(); }\n",
          &["-nostdlib", "-fPIC", "-shared", "-Wl,--no-as-needed", &ldir, &rpath, "-l:libnd9.so", "-l:libver9.so"]);
    build(&d, "libtmp.so", "int tmp_sym(void) { return 1; }\n", &["-nostdlib", "-fPIC", "-shared"]);
    build(&d, "libtmp2.so", "int tmp2_sym(void) { return 2; }\n", &["-nostdlib", "-fPIC", "-shared"]);
    build(&d, "libca9.so", "int caller_sym(void) { return 3; }\n", &["-nostdlib", "-fPIC", "-shared"]);
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let prog = build(&d, "prog_given", GIVEN_NAME_PROG, &["-nostdlib", "-fPIE", "-pie", "-Wl,--export-dynamic", &rpath, &interp, crt1.to_str().unwrap(), libc.to_str().unwrap(), ld.to_str().unwrap(), "-lgcc"]);
    use std::os::unix::process::ExitStatusExt;
    for (how, mut cmd) in [("kernel-started", Command::new(&prog)), ("ld.so PROGRAM", { let mut c = Command::new(&ld); c.arg(&prog); c })] {
        let o = cmd.arg(&*d).output().unwrap();
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!((o.status.code(), o.status.signal()), (Some(0), None), "{how}: given-names check {:?} failed; stderr: {err}", o.status.code());
    }
}
