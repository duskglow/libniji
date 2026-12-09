/* probe.c - DL-22 black-box probe of dlmopen (N-1..N-12). argv[1]: the directory holding libC.so
 * (lib.c plain), libT.so (TLS), libG.so (GDEF), libU.so (GUSE). Each item runs in its own child so
 * one crash cannot hide the others. Prints relations (same/distinct), never addresses.
 * Public interfaces only (dlmopen(3), dlinfo(3), dl_iterate_phdr(3), <link.h> r_debug_extended,
 * backtrace(3), _dl_find_object(3)). Built with -rdynamic so main_only_sym is in the global scope. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <execinfo.h>
#include <link.h>
#include <locale.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

static const char *dir;
static char pbuf[8][4096];
static int pi;
static const char *P(const char *n) {
    char *b = pbuf[pi++ & 7];
    snprintf(b, 4096, "%s/%s", dir, n);
    return b;
}
static const char *E(void) {
    const char *e = dlerror();
    if (!e) return "(null)";
    const char *d = strstr(e, dir);
    static char o[4096];
    if (!d) return e;
    snprintf(o, sizeof o, "%.*s<dir>%s", (int)(d - e), e, d + strlen(dir));
    return o;
}
static long lmid(void *h) {
    Lmid_t l = -99;
    if (dlinfo(h, RTLD_DI_LMID, &l)) return -100;
    return l;
}
#define F(h, n) ((void *(*)())dlsym(h, n))
#define SAME(a, b) ((a) == (b) ? "same" : "distinct")

extern char __libc_single_threaded;
int main_only_sym(void) { return 3; }

static int objs;
static int libc_count;
static int cb(struct dl_phdr_info *i, size_t s, void *d) {
    (void)s; (void)d;
    objs++;
    if (strstr(i->dlpi_name, "libc.so.6")) libc_count++;
    return 0;
}
static void walk(const char *tag) {
    objs = libc_count = 0;
    dl_iterate_phdr(cb, 0);
    printf("%s: dl_iterate_phdr objects=%d libc.so.6=%d\n", tag, objs, libc_count);
}

static void n1_counter(void) {
    void *a = dlmopen(LM_ID_NEWLM, P("libC.so"), RTLD_NOW);
    void *b = dlmopen(LM_ID_NEWLM, P("libC.so"), RTLD_NOW);
    void *c = dlopen(P("libC.so"), RTLD_NOW);
    if (!a || !b || !c) { printf("open failed: %s\n", E()); return; }
    int (*ba)(void) = (int (*)(void))dlsym(a, "bump"), (*bb)(void) = (int (*)(void))dlsym(b, "bump"),
        (*bc)(void) = (int (*)(void))dlsym(c, "bump");
    ba(); ba(); bb(); bc(); bc(); bc();
    printf("counters a=%d b=%d base=%d\n", ba() - 1, bb() - 1, bc() - 1);
    printf("handles a/b %s, a/base %s; counter a/b %s\n", SAME(a, b), SAME(a, c),
           SAME(F(a, "counter_addr")(), F(b, "counter_addr")()));
    printf("lmid a=%ld b=%ld base=%ld\n", lmid(a), lmid(b), lmid(c));
    void *a2 = dlmopen(lmid(a), P("libC.so"), RTLD_NOW);
    printf("dlmopen(lmid a) again: %s handle as a\n", SAME(a2, a));
    void *z = dlmopen(LM_ID_BASE, P("libC.so"), RTLD_NOW);
    printf("dlmopen(LM_ID_BASE) of base-loaded: %s handle as dlopen\n", SAME(z, c));
    void *y = dlmopen(LM_ID_BASE, P("libG.so"), RTLD_NOW);
    void *y2 = dlopen(P("libG.so"), RTLD_NOW | RTLD_NOLOAD);
    printf("dlmopen(LM_ID_BASE) new: lmid=%ld, dlopen NOLOAD %s handle\n", y ? lmid(y) : -1, SAME(y, y2));
    struct link_map *lm = 0;
    dlinfo(a, RTLD_DI_LINKMAP, &lm);
    printf("dlinfo LINKMAP of a %s handle; l_name ends libC.so: %d\n", SAME((void *)lm, a),
           lm && strstr(lm->l_name, "libC.so") != 0);
    walk("after 2 NEWLM + base");
}

static void n2_dlsym(void) {
    void *a = dlmopen(LM_ID_NEWLM, P("libC.so"), RTLD_NOW);
    if (!a) { printf("open failed: %s\n", E()); return; }
    dlerror();
    void *s = dlsym(RTLD_DEFAULT, "nsonly_sym");
    printf("base dlsym(RTLD_DEFAULT, nsonly_sym): %s; %s\n", s ? "found" : "NULL", s ? "" : E());
    void *m = dlsym(a, "main_only_sym");
    printf("dlsym(a, main_only_sym): %s; %s\n", m ? "found" : "NULL", m ? "" : E());
    void *n = F(a, "ns_dlsym_default")("main_only_sym");
    const char *ne = ((const char *(*)(void))dlsym(a, "ns_dlerror"))();
    printf("in-ns dlsym(RTLD_DEFAULT, main_only_sym): %s; %s\n", n ? "found" : "NULL", ne ? "text" : "(null)");
    if (ne) printf("  text: %s\n", strstr(ne, "main_only_sym") ? "names the symbol" : ne);
    void *pp = dlsym(a, "printf");
    printf("dlsym(a, printf) %s base printf; in-ns &printf %s dlsym(a,printf)\n",
           SAME(pp, (void *)&printf), SAME(F(a, "ns_printf_addr")(), pp));
    void *nd = F(a, "ns_dlsym_default")("nsonly_sym");
    printf("in-ns dlsym(RTLD_DEFAULT, nsonly_sym): %s\n", nd ? "found" : "NULL");
    void *dn = F(a, "ns_dlopen_null")();
    printf("in-ns dlopen(NULL): %s base dlopen(NULL); lmid=%ld\n", SAME(dn, dlopen(NULL, RTLD_NOW)),
           dn ? lmid(dn) : -1);
}

static int base_counter;
static int frames_in_ns;
static void *nsbase;
static int bt(void) {
    void *f[64];
    int n = backtrace(f, 64);
    for (int i = 0; i < n; i++) {
        Dl_info di;
        if (dladdr(f[i], &di) && di.dli_fbase == nsbase) frames_in_ns++;
    }
    base_counter = n;
    return 5;
}
static void n3_unwind(void) {
    void *a = dlmopen(LM_ID_NEWLM, P("libC.so"), RTLD_NOW);
    if (!a) { printf("open failed: %s\n", E()); return; }
    void *fn = dlsym(a, "ns_call");
    Dl_info di;
    int ok = dladdr(fn, &di);
    printf("base dladdr(ns function): %d sname=%s fname ends libC.so: %d\n", ok, ok && di.dli_sname ? di.dli_sname : "-",
           ok && strstr(di.dli_fname, "libC.so") != 0);
    nsbase = ok ? di.dli_fbase : 0;
    struct dl_find_object fo;
    int r = _dl_find_object(fn, &fo);
    printf("_dl_find_object(ns function): %d, eh_frame %s, link_map %s handle\n", r,
           r == 0 && fo.dlfo_eh_frame ? "set" : "null", r == 0 ? SAME((void *)fo.dlfo_link_map, a) : "-");
    int v = ((int (*)(int (*)(void)))fn)(bt);
    printf("backtrace through ns frame: ret=%d frames>=4: %d, frames in ns object: %d\n", v, base_counter >= 4,
           frames_in_ns);
}

static void *thr(void *x) { return x; }
static void n4_libc(void) {
    setenv("NSPROBE_BEFORE", "1", 1);
    void *a = dlmopen(LM_ID_NEWLM, P("libC.so"), RTLD_NOW);
    if (!a) { printf("open failed: %s\n", E()); return; }
    setenv("NSPROBE_AFTER", "1", 1);
    printf("environ %s; ns getenv(BEFORE)=%s getenv(AFTER)=%s\n", SAME(F(a, "ns_environ")(), (void *)environ),
           (char *)F(a, "ns_getenv")("NSPROBE_BEFORE") ?: "NULL", (char *)F(a, "ns_getenv")("NSPROBE_AFTER") ?: "NULL");
    ((int (*)(const char *, const char *))dlsym(a, "ns_setenv"))("NSPROBE_NS", "1");
    printf("base getenv(NS)=%s; environ after ns setenv %s\n", getenv("NSPROBE_NS") ?: "NULL",
           SAME(F(a, "ns_environ")(), (void *)environ));
    ((void (*)(int))dlsym(a, "ns_errno_set"))(77);
    errno = 5;
    printf("errno ns=%d base=%d\n", ((int (*)(void))dlsym(a, "ns_errno_get"))(), errno);
    printf("stdout %s\n", SAME(F(a, "ns_stdout")(), (void *)stdout));
    size_t (*inuse)(void) = (size_t(*)(void))dlsym(a, "ns_inuse");
    size_t i0 = inuse();
    void *big = malloc(50000);
    size_t i1 = inuse();
    void *nb = F(a, "ns_malloc")(50000);
    size_t i2 = inuse();
    printf("ns heap in use: base malloc moved it %s; ns malloc moved it %s\n", i1 == i0 ? "no" : "yes",
           i2 > i1 ? "yes" : "no");
    free(big);
    ((void (*)(void *))dlsym(a, "ns_free"))(nb);
    const char *(*sl)(int, const char *) = (const char *(*)(int, const char *))dlsym(a, "ns_setlocale");
    const char *r = sl(LC_ALL, "C.UTF-8");
    printf("ns setlocale(C.UTF-8)=%s; base LC_ALL=%s\n", r ? r : "NULL", setlocale(LC_ALL, 0));
    printf("pid %s; pthread_self %s; progname ns=%s\n",
           ((pid_t(*)(void))dlsym(a, "ns_getpid"))() == getpid() ? "same" : "distinct",
           SAME(F(a, "ns_self")(), (void *)pthread_self()), (char *)F(a, "ns_progname")());
    int (*single)(void) = (int (*)(void))dlsym(a, "ns_single");
    printf("__libc_single_threaded ns=%d base=%d\n", single(), __libc_single_threaded);
    pthread_t t;
    pthread_create(&t, 0, thr, 0);
    pthread_join(t, 0);
    printf("after base pthread_create: ns=%d base=%d\n", single(), __libc_single_threaded);
    printf("ns pthread_create+join: %d\n", ((int (*)(void))dlsym(a, "ns_thread"))());
    printf("after ns thread: ns=%d base=%d\n", single(), __libc_single_threaded);
    fflush(stdout);
    ((int (*)(const char *))dlsym(a, "ns_puts"))("ns-buffered\n");
    printf("base-line\n");
    fflush(stdout);
    printf("(base flushed)\n");
    fflush(stdout);
    ((int (*)(void))dlsym(a, "ns_flush"))();
}

static void n5_limit(void) {
    int n = 0;
    void *h;
    void *first = 0;
    while (n < 4096 && (h = dlmopen(LM_ID_NEWLM, P("libC.so"), RTLD_NOW))) {
        if (!first) first = h;
        n++;
    }
    printf("NEWLM successes: %d; then: %s\n", n, n < 4096 ? E() : "(cap of probe)");
    if (first) {
        long l = lmid(first);
        dlclose(first);
        void *h2 = dlmopen(LM_ID_NEWLM, P("libC.so"), RTLD_NOW);
        printf("after dlclose of ns %ld: NEWLM %s, lmid=%ld\n", l, h2 ? "ok" : E(), h2 ? lmid(h2) : -1);
    }
}

static void n6_errors(void) {
    void *h = dlmopen(99, P("libC.so"), RTLD_NOW);
    printf("dlmopen(99): %s\n", h ? "ok" : E());
    h = dlmopen(-5, P("libC.so"), RTLD_NOW);
    printf("dlmopen(-5): %s\n", h ? "ok" : E());
    h = dlmopen(LM_ID_NEWLM, P("libC.so"), RTLD_NOW | RTLD_GLOBAL);
    printf("dlmopen(NEWLM, GLOBAL): %s\n", h ? "ok" : E());
    if (h) printf("  lmid=%ld\n", lmid(h));
    h = dlmopen(LM_ID_NEWLM, 0, RTLD_NOW);
    printf("dlmopen(NEWLM, NULL): %s\n", h ? "ok" : E());
    if (h) printf("  lmid=%ld, %s dlopen(NULL)\n", lmid(h), SAME(h, dlopen(NULL, RTLD_NOW)));
    h = dlmopen(LM_ID_NEWLM, P("nonexistent.so"), RTLD_NOW);
    printf("dlmopen(NEWLM, missing): %s\n", h ? "ok" : E());
    h = dlmopen(LM_ID_NEWLM, P("libC.so"), 0);
    printf("dlmopen(NEWLM, mode 0): %s\n", h ? "ok" : E());
    h = dlmopen(LM_ID_NEWLM, P("libC.so"), RTLD_NOW | RTLD_NOLOAD);
    printf("dlmopen(NEWLM, NOLOAD): %s\n", h ? "ok" : E());
    void *a = dlmopen(LM_ID_NEWLM, P("libC.so"), RTLD_NOW);
    h = dlmopen(lmid(a), P("libC.so"), RTLD_NOW | RTLD_NOLOAD);
    printf("dlmopen(lmid a, NOLOAD): %s\n", h ? SAME(h, a) : E());
    h = dlmopen(lmid(a), P("libG.so"), RTLD_NOW | RTLD_NOLOAD);
    printf("dlmopen(lmid a, NOLOAD, not there): %s\n", h ? "ok" : E());
}

static void n7_global(void) {
    void *g = dlmopen(LM_ID_NEWLM, P("libG.so"), RTLD_NOW);
    if (!g) { printf("open failed: %s\n", E()); return; }
    long l = lmid(g);
    void *u = dlmopen(l, P("libU.so"), RTLD_NOW);
    printf("U in ns of LOCAL G: %s\n", u ? "ok" : E());
    void *g2 = dlmopen(l, P("libG.so"), RTLD_NOW | RTLD_GLOBAL);
    printf("re-open G GLOBAL in ns: %s\n", g2 ? SAME(g2, g) : E());
    u = dlmopen(l, P("libU.so"), RTLD_NOW);
    printf("U in ns after G GLOBAL: %s\n", u ? "ok" : E());
    if (u) printf("  guse()=%d\n", ((int (*)(void))dlsym(u, "guse"))());
    void *t = dlmopen(l, P("libT.so"), RTLD_NOW | RTLD_GLOBAL);
    printf("fresh open GLOBAL into existing ns: %s\n", t ? "ok" : E());
    void *ub = dlopen(P("libU.so"), RTLD_NOW);
    printf("U in base: %s\n", ub ? "ok" : E());
    void *nd = F(g, "ns_dlsym_default")("gdef");
    printf("in-ns dlsym(RTLD_DEFAULT, gdef) after GLOBAL: %s\n", nd ? "found" : "NULL");
}

static void n8_tls(void) {
    void *a = dlmopen(LM_ID_NEWLM, P("libT.so"), RTLD_NOW);
    void *b = dlopen(P("libT.so"), RTLD_NOW);
    if (!a || !b) { printf("open failed: %s\n", E()); return; }
    size_t ma = 0, mb = 0;
    dlinfo(a, RTLD_DI_TLS_MODID, &ma);
    dlinfo(b, RTLD_DI_TLS_MODID, &mb);
    printf("TLS modid ns=%zu base=%zu (%s)\n", ma, mb, ma == mb ? "same" : "distinct");
    int *ta = (int *)F(a, "tls_addr")(), *tb = (int *)F(b, "tls_addr")();
    printf("tls var %s; values %d %d\n", SAME((void *)ta, (void *)tb), *ta, *tb);
    void *ds = dlsym(a, "tlsvar");
    printf("dlsym(a, tlsvar) %s tls_addr\n", SAME(ds, (void *)ta));
}

static void n9_rdebug(void) {
    void *a = dlmopen(LM_ID_NEWLM, P("libC.so"), RTLD_NOW);
    if (!a) { printf("open failed: %s\n", E()); return; }
    /* ld.so's own rendezvous through DT_DEBUG (the program's _r_debug may be a 40-byte copy). */
    struct r_debug_extended *r = 0;
    for (ElfW(Dyn) *d = _DYNAMIC; d->d_tag != DT_NULL; d++)
        if (d->d_tag == DT_DEBUG) r = (struct r_debug_extended *)d->d_un.d_ptr;
    if (!r) { printf("no DT_DEBUG\n"); return; }
    printf("r_version=%d\n", r->base.r_version);
    int ns = 0;
    for (struct r_debug_extended *p = r; p && ns < 10; p = p->r_next) {
        int k = 0, lc = 0;
        for (struct link_map *m = p->base.r_map; m; m = m->l_next) {
            k++;
            if (strstr(m->l_name, "libc.so.6")) lc++;
        }
        printf("ns %d: version=%d objects=%d libc=%d state=%d ldbase %s brk %s\n", ns, p->base.r_version, k, lc,
               p->base.r_state, SAME((void *)p->base.r_ldbase, (void *)r->base.r_ldbase),
               SAME((void *)p->base.r_brk, (void *)r->base.r_brk));
        ns++;
    }
    struct link_map *lm = a;
    while (lm->l_prev) lm = lm->l_prev;
    printf("ns list head l_name=\"%s\"\n", strstr(lm->l_name, "libC.so") ? "libC.so" : lm->l_name);
    walk("after one NEWLM");
    dlclose(a);
    int ns2 = 0;
    for (struct r_debug_extended *p = r; p && ns2 < 10; p = p->r_next) ns2++;
    printf("after dlclose: r_next chain length %d, ns1 r_map %s\n", ns2,
           r->r_next ? (r->r_next->base.r_map ? "set" : "null") : "-");
    walk("after dlclose");
}

static void n10_exit(void) {
    void *a = dlmopen(LM_ID_NEWLM, P("libC.so"), RTLD_NOW);
    if (!a) { printf("open failed: %s\n", E()); return; }
    ((void (*)(void))dlsym(a, "ns_atexit_reg"))();
    printf("exit with ns atexit registered\n");
    fflush(stdout);
}

static void n11_dlopen_in_ns(void) {
    void *a = dlmopen(LM_ID_NEWLM, P("libC.so"), RTLD_NOW);
    if (!a) { printf("open failed: %s\n", E()); return; }
    void *g = F(a, "ns_dlopen")(P("libG.so"));
    printf("in-ns dlopen(libG): %s lmid=%ld\n", g ? "ok" : E(), g ? lmid(g) : -1);
    void *gb = dlopen(P("libG.so"), RTLD_NOW | RTLD_NOLOAD);
    printf("base NOLOAD of libG after in-ns dlopen: %s\n", gb ? "found" : "not loaded");
    void *b = F(a, "ns_dlmopen_base")(P("libT.so"));
    printf("in-ns dlmopen(LM_ID_BASE, libT): %s lmid=%ld\n", b ? "ok" : E(), b ? lmid(b) : -1);
    void *lc = F(a, "ns_dlopen")("libc.so.6");
    printf("in-ns dlopen(libc.so.6) lmid=%ld, %s base libc handle\n", lc ? lmid(lc) : -1,
           SAME(lc, dlopen("libc.so.6", RTLD_NOW | RTLD_NOLOAD)));
}

/* N-12: the vDSO's name from another namespace (the base answers it with the vDSO's handle). */
static void n12_vdso(void) {
    void *v = dlopen("linux-vdso.so.1", RTLD_NOW | RTLD_NOLOAD);
    printf("base dlopen(vdso, NOLOAD): %s\n", v ? "ok" : E());
    void *h = dlmopen(LM_ID_NEWLM, "linux-vdso.so.1", RTLD_NOW);
    printf("dlmopen(NEWLM, vdso): %s\n", h ? SAME(h, v) : E());
    void *a = dlmopen(LM_ID_NEWLM, P("libC.so"), RTLD_NOW);
    if (!a) { printf("open failed: %s\n", E()); return; }
    h = dlmopen(lmid(a), "linux-vdso.so.1", RTLD_NOW | RTLD_NOLOAD);
    printf("dlmopen(lmid a, vdso, NOLOAD): %s\n", h ? SAME(h, v) : E());
    h = F(a, "ns_dlopen_mode")("linux-vdso.so.1", RTLD_NOW | RTLD_NOLOAD);
    printf("in-ns dlopen(vdso, NOLOAD): %s\n", h ? SAME(h, v) : (const char *)F(a, "ns_dlerror")());
    h = F(a, "ns_dlopen_mode")("linux-vdso.so.1", RTLD_NOW);
    printf("in-ns dlopen(vdso): %s\n", h ? SAME(h, v) : (const char *)F(a, "ns_dlerror")());
}

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    dir = argv[1];
    static void (*items[])(void) = {n1_counter, n2_dlsym, n3_unwind, n4_libc, n5_limit,
                                    n6_errors, n7_global, n8_tls, n9_rdebug, n10_exit, n11_dlopen_in_ns, n12_vdso};
    unsigned only = argc > 2 ? (unsigned)atoi(argv[2]) : 0;
    for (unsigned i = 0; i < sizeof items / sizeof *items; i++) {
        if (only && i + 1 != only) continue;
        printf("== N-%u\n", i + 1);
        fflush(stdout);
        pid_t p = fork();
        if (p == 0) { items[i](); fflush(stdout); exit(0); }
        int st;
        waitpid(p, &st, 0);
        if (!WIFEXITED(st) || WEXITSTATUS(st)) printf("(child status %#x)\n", st);
    }
    return 0;
}
