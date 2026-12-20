/* Spec C0.5 (s0_6_c0_5_0) and §12.6 (s12_6_c_2): fortified printf `%n` protection with C23
 * `%wf<N>n` length modifiers and with format strings residing in loaded shared libraries (both
 * DT_NEEDED and dlopen'd). Read-only format strings in the executable and in loaded DSOs succeed;
 * writable format strings in DSO `.data`, stack, heap, or RW mmap abort with SIGABRT. */
/* LINK-HELPERS: pf_dso_start */
/* DLOPEN-HELPERS: pf_dso_open */
#undef _FORTIFY_SOURCE
#define _GNU_SOURCE
#include <dlfcn.h>
#include <signal.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>
#include <wchar.h>
#include "expect_crash.h"

extern int __printf_chk(int, const char *, ...);
extern int __fprintf_chk(FILE *, int, const char *, ...);
extern int __sprintf_chk(char *, int, size_t, const char *, ...);
extern int __snprintf_chk(char *, size_t, int, size_t, const char *, ...);
extern int __swprintf_chk(wchar_t *, size_t, int, size_t, const wchar_t *, ...);

extern const char *pf_dso_start_ro_n(void);
extern const char *pf_dso_start_ro_wf32n(void);
extern const wchar_t *pf_dso_start_wro_n(void);
extern const wchar_t *pf_dso_start_wro_wf32n(void);
extern char *pf_dso_start_rw_n(void);
extern char *pf_dso_start_rw_wf32n(void);
extern int pf_dso_start_call_ro_n(int *);
extern int pf_dso_start_call_ro_wf32n(int_fast32_t *);
extern int pf_dso_start_call_wro_wf32n(int_fast32_t *);

static int fails;
#define CHECK(c) do { if (!(c)) { fprintf(stderr, "s12_fortify_printf_dso: line %d: %s\n", __LINE__, #c); fails++; } } while (0)

static const char *volatile target_fmt;
static const wchar_t *volatile target_wfmt;
static int_fast64_t sink_fast;
static int sink_int;

static int aborts(void (*fn)(void))
{
    fflush(NULL);
    pid_t pid = fork();
    if (pid == 0) {
        expect_crash();
        fn();
        _exit(0);
    }
    int st = -1;
    return pid > 0 && waitpid(pid, &st, 0) == pid && WIFSIGNALED(st) && WTERMSIG(st) == SIGABRT;
}

static void call_snprintf_fast(void)
{
    char b[32];
    __snprintf_chk(b, sizeof b, 1, sizeof b, target_fmt, &sink_fast);
}

static void call_sprintf_fast(void)
{
    char b[32];
    __sprintf_chk(b, 1, sizeof b, target_fmt, &sink_fast);
}

static void call_printf_fast(void)
{
    __printf_chk(1, target_fmt, &sink_fast);
}

static void call_fprintf_fast(void)
{
    __fprintf_chk(stderr, 1, target_fmt, &sink_fast);
}

static void call_snprintf_int(void)
{
    char b[32];
    __snprintf_chk(b, sizeof b, 1, sizeof b, target_fmt, &sink_int);
}

static void call_swprintf_fast(void)
{
    wchar_t b[32];
    __swprintf_chk(b, 32, 1, 32, target_wfmt, &sink_fast);
}

int main(void)
{
    const char *dir = getenv("CONF_HELPERS");
    if (dir == NULL) {
        fprintf(stderr, "s12_fortify_printf_dso: CONF_HELPERS unset\n");
        return 99;
    }

    /* (a) Writable `%wf8n`, `%wf16n`, `%wf32n`, `%wf64n` rejected under flag > 0. */
    char rw_wf8[] = "ab%wf8n";
    char rw_wf16[] = "ab%wf16n";
    char rw_wf32[] = "ab%wf32n";
    char rw_wf64[] = "ab%wf64n";
    wchar_t w_rw_wf32[] = L"ab%wf32n";

    target_fmt = rw_wf8;
    CHECK(aborts(call_snprintf_fast));
    target_fmt = rw_wf16;
    CHECK(aborts(call_snprintf_fast));
    target_fmt = rw_wf32;
    CHECK(aborts(call_snprintf_fast));
    CHECK(aborts(call_sprintf_fast));
    CHECK(aborts(call_printf_fast));
    CHECK(aborts(call_fprintf_fast));
    target_fmt = rw_wf64;
    CHECK(aborts(call_snprintf_fast));
    target_wfmt = w_rw_wf32;
    CHECK(aborts(call_swprintf_fast));

    /* (b) Read-only `%wf<N>n` allowed under flag > 0, storing full `int_fast<N>_t`. */
    {
        char b[16];
        int_fast8_t f8 = -1;
        int_fast16_t f16 = -1;
        int_fast32_t f32 = -1;
        int_fast64_t f64 = -1;
        CHECK(__snprintf_chk(b, sizeof b, 1, sizeof b, "ab%wf8n", &f8) == 2 && f8 == 2 && strcmp(b, "ab") == 0);
        CHECK(__snprintf_chk(b, sizeof b, 1, sizeof b, "ab%wf16n", &f16) == 2 && f16 == 2 && strcmp(b, "ab") == 0);
        CHECK(__snprintf_chk(b, sizeof b, 1, sizeof b, "ab%wf32n", &f32) == 2 && f32 == 2 && strcmp(b, "ab") == 0);
        CHECK(__snprintf_chk(b, sizeof b, 1, sizeof b, "ab%wf64n", &f64) == 2 && f64 == 2 && strcmp(b, "ab") == 0);
        wchar_t wb[16];
        f32 = -1;
        CHECK(__swprintf_chk(wb, 16, 1, 16, L"ab%wf32n", &f32) == 2 && f32 == 2 && wcscmp(wb, L"ab") == 0);
    }

    /* (c1) DT_NEEDED shared library: read-only format strings succeed, writable ones abort. */
    {
        char b[16];
        wchar_t wb[16];
        int n = -1;
        int_fast32_t f32 = -1;
        CHECK(pf_dso_start_call_ro_n(&n) == 2 && n == 2);
        CHECK(pf_dso_start_call_ro_wf32n(&f32) == 2 && f32 == 2);
        f32 = -1;
        CHECK(pf_dso_start_call_wro_wf32n(&f32) == 2 && f32 == 2);
        n = -1;
        CHECK(__snprintf_chk(b, sizeof b, 1, sizeof b, pf_dso_start_ro_n(), &n) == 2 && n == 2);
        f32 = -1;
        CHECK(__snprintf_chk(b, sizeof b, 1, sizeof b, pf_dso_start_ro_wf32n(), &f32) == 2 && f32 == 2);
        n = -1;
        CHECK(__swprintf_chk(wb, 16, 1, 16, pf_dso_start_wro_n(), &n) == 2 && n == 2);
        f32 = -1;
        CHECK(__swprintf_chk(wb, 16, 1, 16, pf_dso_start_wro_wf32n(), &f32) == 2 && f32 == 2);
        target_fmt = pf_dso_start_rw_n();
        CHECK(aborts(call_snprintf_int));
        target_fmt = pf_dso_start_rw_wf32n();
        CHECK(aborts(call_snprintf_fast));
    }

    /* (c2) dlopen'd shared library: read-only format strings succeed, writable ones abort. */
    char path[4096];
    snprintf(path, sizeof path, "%s/libpf_dso_open.so", dir);
    void *h = dlopen(path, RTLD_NOW);
    CHECK(h != NULL);
    if (h != NULL) {
        const char *(*open_ro_n)(void) = (const char *(*)(void))dlsym(h, "pf_dso_open_ro_n");
        const char *(*open_ro_wf32n)(void) = (const char *(*)(void))dlsym(h, "pf_dso_open_ro_wf32n");
        char *(*open_rw_n)(void) = (char *(*)(void))dlsym(h, "pf_dso_open_rw_n");
        char *(*open_rw_wf32n)(void) = (char *(*)(void))dlsym(h, "pf_dso_open_rw_wf32n");
        int (*open_call_ro_n)(int *) = (int (*)(int *))dlsym(h, "pf_dso_open_call_ro_n");
        int (*open_call_ro_wf32n)(int_fast32_t *) = (int (*)(int_fast32_t *))dlsym(h, "pf_dso_open_call_ro_wf32n");
        CHECK(open_ro_n && open_ro_wf32n && open_rw_n && open_rw_wf32n && open_call_ro_n && open_call_ro_wf32n);
        if (open_ro_n && open_ro_wf32n && open_rw_n && open_rw_wf32n && open_call_ro_n && open_call_ro_wf32n) {
            char b[16];
            int n = -1;
            int_fast32_t f32 = -1;
            CHECK(open_call_ro_n(&n) == 2 && n == 2);
            CHECK(open_call_ro_wf32n(&f32) == 2 && f32 == 2);
            n = -1;
            CHECK(__snprintf_chk(b, sizeof b, 1, sizeof b, open_ro_n(), &n) == 2 && n == 2);
            f32 = -1;
            CHECK(__snprintf_chk(b, sizeof b, 1, sizeof b, open_ro_wf32n(), &f32) == 2 && f32 == 2);
            target_fmt = open_rw_n();
            CHECK(aborts(call_snprintf_int));
            target_fmt = open_rw_wf32n();
            CHECK(aborts(call_snprintf_fast));
        }
        dlclose(h);
    }

    /* Heap and RW mmap format strings still abort. */
    char *heap_fmt = strdup("ab%wf32n");
    CHECK(heap_fmt != NULL);
    if (heap_fmt != NULL) {
        target_fmt = heap_fmt;
        CHECK(aborts(call_snprintf_fast));
        free(heap_fmt);
    }
    char *mm = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(mm != MAP_FAILED);
    if (mm != MAP_FAILED) {
        strcpy(mm, "ab%n");
        target_fmt = mm;
        CHECK(aborts(call_snprintf_int));
        strcpy(mm, "ab%wf32n");
        target_fmt = mm;
        CHECK(aborts(call_snprintf_fast));
        munmap(mm, 4096);
    }

    return fails ? 1 : 0;
}
