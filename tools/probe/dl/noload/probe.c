/* Which failing dl* calls leave a dlerror text (DLOPEN-NOLOAD-ERROR). probe DIR: DIR holds lib.so
 * (a valid object, never loaded before its row), zero.so (4096 zero bytes), the directory sub/,
 * exec.bin (an ET_EXEC program), pie.bin (a PIE) and xstack.so (an object asking for an executable
 * stack); the K rows write their files next to them. Each row prints the result and dlerror() (DIR
 * shown as <DIR>). Public interfaces only. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <elf.h>
#include <fcntl.h>
#include <link.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>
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

/* K rows: one file per kind of refusal, opened by path in a fresh child, first with RTLD_NOLOAD,
 * then without (so a row shows whether the NOLOAD text is the plain one). The child prints the
 * row; the parent prints "signal N" if the child dies. */
static unsigned char lib[1 << 20];
static size_t liblen;
static void open_kind(const char *row, const char *name) {
    for (int noload = 1; noload >= 0; noload--) {
        char r[64];
        snprintf(r, sizeof r, "%s %s", row, noload ? "noload" : "plain");
        fflush(stdout);
        pid_t pid = fork();
        if (pid == 0) {
            alarm(30);
            pend();
            show(r, !dlopen(at(name), RTLD_NOW | (noload ? RTLD_NOLOAD : 0)));
            fflush(stdout);
            _exit(0);
        }
        int st = 0;
        waitpid(pid, &st, 0);
        if (WIFSIGNALED(st)) printf("%-34s signal %d\n", r, WTERMSIG(st));
    }
}
static void put(const char *name, const void *p, size_t n) {
    int fd = open(at(name), O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd < 0 || write(fd, p, n) != (ssize_t)n) { perror(name); exit(2); }
    close(fd);
}
static Elf64_Ehdr *eh(unsigned char *b) { return (Elf64_Ehdr *)b; }
static Elf64_Phdr *ph(unsigned char *b, int i) { return (Elf64_Phdr *)(b + eh(b)->e_phoff) + i; }
static void retype(unsigned char *b, Elf64_Word from, Elf64_Word to, int all) {
    for (int i = 0; i < eh(b)->e_phnum; i++)
        if (ph(b, i)->p_type == from) { ph(b, i)->p_type = to; if (!all) return; }
}
static void k_class32(unsigned char *b) { b[EI_CLASS] = ELFCLASS32; }
static void k_class3(unsigned char *b) { b[EI_CLASS] = 3; }
static void k_data(unsigned char *b) { b[EI_DATA] = ELFDATA2MSB; }
static void k_osabi(unsigned char *b) { b[EI_OSABI] = 99; }
static void k_identver(unsigned char *b) { b[EI_VERSION] = 0; }
static void k_version(unsigned char *b) { eh(b)->e_version = 0; }
static void k_phentsize(unsigned char *b) { eh(b)->e_phentsize = 32; }
static void k_type(unsigned char *b) { eh(b)->e_type = ET_REL; }
static void k_machine(unsigned char *b) { eh(b)->e_machine = EM_AARCH64; }
static void k_phoff(unsigned char *b) { eh(b)->e_phoff = 1u << 30; }
static void k_ehsize(unsigned char *b) { eh(b)->e_ehsize = 0; }
static void k_phnum0(unsigned char *b) { eh(b)->e_phnum = 0; }
static void k_noload(unsigned char *b) { retype(b, PT_LOAD, PT_NULL, 1); }
static void k_nodyn(unsigned char *b) { retype(b, PT_DYNAMIC, PT_NULL, 0); }
static void k_misalign(unsigned char *b) {
    for (int i = 0; i < eh(b)->e_phnum; i++)
        if (ph(b, i)->p_type == PT_LOAD && ph(b, i)->p_offset) { ph(b, i)->p_vaddr += 1; ph(b, i)->p_paddr += 1; return; }
}
static void k_align3(unsigned char *b) {
    for (int i = 0; i < eh(b)->e_phnum; i++)
        if (ph(b, i)->p_type == PT_LOAD) { ph(b, i)->p_align = 3; return; }
}
/* A copy of lib.so with `edit` applied, then its K row. */
static void variant(const char *row, const char *name, void (*edit)(unsigned char *)) {
    static unsigned char buf[sizeof lib];
    memcpy(buf, lib, liblen);
    edit(buf);
    put(name, buf, liblen);
    open_kind(row, name);
}
static void kinds(void) {
    int fd = open(at("lib.so"), O_RDONLY);
    ssize_t n = fd < 0 ? -1 : read(fd, lib, sizeof lib);
    if (n <= 0 || n == (ssize_t)sizeof lib) { fprintf(stderr, "probe: cannot read lib.so\n"); exit(2); }
    liblen = (size_t)n;
    close(fd);
    put("short.so", lib, 32);
    open_kind("K1 too short", "short.so");
    variant("K2 class 32", "class32.so", k_class32);
    variant("K3 class 3", "class3.so", k_class3);
    variant("K4 big-endian data", "data.so", k_data);
    variant("K5 OS ABI 99", "osabi.so", k_osabi);
    variant("K6 EI_VERSION 0", "identver.so", k_identver);
    variant("K7 e_version 0", "version.so", k_version);
    variant("K8 phentsize 32", "phentsize.so", k_phentsize);
    variant("K9 ET_REL", "type.so", k_type);
    variant("K10 EM_AARCH64", "machine.so", k_machine);
    variant("K11 phoff past end", "phoff.so", k_phoff);
    put("trunc.so", lib, 200);
    open_kind("K12 cut after 200 bytes", "trunc.so");
    variant("K13 ehsize 0", "ehsize.so", k_ehsize);
    variant("K14 phnum 0", "phnum0.so", k_phnum0);
    variant("K15 no PT_LOAD", "noptload.so", k_noload);
    variant("K16 misaligned PT_LOAD", "misalign.so", k_misalign);
    variant("K17 no PT_DYNAMIC", "nodyn.so", k_nodyn);
    open_kind("K18 ET_EXEC executable", "exec.bin");
    open_kind("K19 PIE executable", "pie.bin");
    open_kind("K20 executable stack", "xstack.so");
    variant("K21 p_align 3", "align3.so", k_align3);
}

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
    kinds();
    return 0;
}
