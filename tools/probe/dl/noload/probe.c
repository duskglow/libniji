/* Which failing dl* calls leave a dlerror text (DLOPEN-NOLOAD-ERROR). probe DIR: DIR holds lib.so
 * (a valid object, never loaded before its row), zero.so (4096 zero bytes) and the directory sub/.
 * Each row prints the result and dlerror() (DIR shown as <DIR>). Public interfaces only. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <link.h>
#include <stdio.h>
#include <string.h>
static const char *dir;
static char path[4096];
static void show(const char *row, int failed) {
    const char *e = dlerror();
    char out[8192];
    size_t o = 0, dl = strlen(dir);
    for (const char *p = e ? e : "(no text)"; *p && o + dl + 8 < sizeof out;) {
        if (strncmp(p, dir, dl) == 0) { memcpy(out + o, "<DIR>", 5); o += 5; p += dl; }
        else out[o++] = *p++;
    }
    out[o] = 0;
    printf("%-34s %s text=%s\n", row, failed ? "fail" : "ok  ", out);
}
static const char *at(const char *name) { snprintf(path, sizeof path, "%s/%s", dir, name); return path; }
static void pend(void) { dlopen("/nonexistent/pending.so", RTLD_NOW); }
int main(int argc, char **argv) {
    if (argc < 2) return 2;
    dir = argv[1];
    show("N1 noload missing path", !dlopen(at("none.so"), RTLD_NOW | RTLD_NOLOAD));
    show("N2 noload missing bare", !dlopen("libnone-probe.so", RTLD_NOW | RTLD_NOLOAD));
    show("N3 noload existing path", !dlopen(at("lib.so"), RTLD_NOW | RTLD_NOLOAD));
    pend(); show("N4 pending, noload existing path", !dlopen(at("lib.so"), RTLD_NOW | RTLD_NOLOAD));
    pend(); show("N5 pending, noload missing path", !dlopen(at("none.so"), RTLD_NOW | RTLD_NOLOAD));
    show("N6 noload non-ELF file", !dlopen(at("zero.so"), RTLD_NOW | RTLD_NOLOAD));
    show("N7 noload directory", !dlopen(at("sub"), RTLD_NOW | RTLD_NOLOAD));
    show("N8 noload missing dir in path", !dlopen(at("nodir/lib.so"), RTLD_NOW | RTLD_NOLOAD));
    show("N9 noload bad mode bit", !dlopen(at("lib.so"), RTLD_NOW | RTLD_NOLOAD | 0x40));
    show("N10 noload global missing", !dlopen(at("none.so"), RTLD_NOW | RTLD_NOLOAD | RTLD_GLOBAL));
    show("N11 dlmopen newlm noload", !dlmopen(LM_ID_NEWLM, at("lib.so"), RTLD_NOW | RTLD_NOLOAD));
    show("N12 dlmopen base noload missing", !dlmopen(LM_ID_BASE, at("none.so"), RTLD_NOW | RTLD_NOLOAD));
    void *h = dlopen(at("lib.so"), RTLD_NOW);
    show("N13 load lib.so", !h);
    show("N14 noload loaded", !dlopen(at("lib.so"), RTLD_NOW | RTLD_NOLOAD));
    show("S1 dlsym missing", !dlsym(h, "no_such_symbol"));
    show("S2 dlsym default missing", !dlsym(RTLD_DEFAULT, "no_such_symbol"));
    show("S3 dlsym next missing", !dlsym(RTLD_NEXT, "no_such_symbol"));
    show("S4 dlvsym bad version", !dlvsym(h, "gaps_fn", "NOVER_1"));
    show("S5 dlvsym missing", !dlvsym(RTLD_DEFAULT, "no_such_symbol", "GLIBC_2.2.5"));
    int v = 0;
    show("I1 dlinfo bad request", dlinfo(h, 9999, &v) != 0);
    pend(); Dl_info di;
    show("A1 pending, dladdr unmapped", !dladdr((void *)16, &di));
    pend(); show("A2 pending, dladdr hit", !dladdr((void *)&main, &di));
    return 0;
}
