/* STDIO-ENGINE-DESIGN-ANALYSIS: per-call user instructions across the printf / scanf / strto* /
 * strfmon family, libniji (static, bench link line) vs the host C library (dynamic). Each row
 * calls through a volatile pointer. With CBENCH_COUNTERS=1 each row prints a `ctr` line (see
 * bench/c/cbench_counters.h). On the host build an LD_PRELOAD shim (allocshim.c) counts
 * malloc/calloc/realloc calls; rows print `alloc<TAB>name<TAB>per-call`. Each row's result text
 * is printed once (`out` lines) so both libraries' outputs can be compared. */
#undef _FORTIFY_SOURCE
#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <wchar.h>
#include <monetary.h>
#include <fcntl.h>
#include "cbench_counters.h"

extern long shim_allocs __attribute__((weak));
static long allocs(void) { return &shim_allocs ? shim_allocs : -1; }

static volatile long sink;

#define ROW(name, iters, expr)                                                     \
    do {                                                                           \
        long a0 = allocs();                                                        \
        ctr_begin();                                                               \
        for (int round = 0; round < 3; round++) {                                  \
            long acc = 0;                                                          \
            for (long i = 0; i < (iters); i++)                                     \
                acc += (long)(expr);                                               \
            sink = acc;                                                            \
        }                                                                          \
        ctr_end(name, 3.0 * (double)(iters));                                      \
        long a1 = allocs();                                                        \
        if (a0 >= 0)                                                               \
            fprintf(stderr, "alloc\t%s\t%.3f\n", name, (double)(a1 - a0) / (3.0 * (double)(iters))); \
    } while (0)

static int (*volatile snprintf_fn)(char *, size_t, const char *, ...) = snprintf;
static int (*volatile fprintf_fn)(FILE *, const char *, ...) = fprintf;
static int (*volatile dprintf_fn)(int, const char *, ...) = dprintf;
static int (*volatile asprintf_fn)(char **, const char *, ...) = asprintf;
static int (*volatile swprintf_fn)(wchar_t *, size_t, const wchar_t *, ...) = swprintf;
static int (*volatile fwprintf_fn)(FILE *, const wchar_t *, ...) = fwprintf;
static int (*volatile sscanf_fn)(const char *, const char *, ...) = sscanf;
static int (*volatile fscanf_fn)(FILE *, const char *, ...) = fscanf;
static long (*volatile strtol_fn)(const char *, char **, int) = strtol;
static unsigned long (*volatile strtoul_fn)(const char *, char **, int) = strtoul;
static double (*volatile strtod_fn)(const char *, char **) = strtod;
static float (*volatile strtof_fn)(const char *, char **) = strtof;
static int (*volatile strfromd_fn)(char *, size_t, const char *, double) = strfromd;
static ssize_t (*volatile strfmon_fn)(char *, size_t, const char *, ...) = strfmon;
static FILE *(*volatile fopen_fn)(const char *, const char *) = fopen;
static int (*volatile fclose_fn)(FILE *) = fclose;
static FILE *(*volatile fmemopen_fn)(void *, size_t, const char *) = fmemopen;

static char buf[512];
static wchar_t wbuf[128];
static char longin[4200];
static char numbers[600000];
static FILE *memin;

static int asp(long i)
{
    char *p = NULL;
    int n = asprintf_fn(&p, "%d", (int)i);
    free(p);
    return n;
}

static int fscan1(void)
{
    int v = 0;
    if (fscanf_fn(memin, "%d", &v) != 1) {
        rewind(memin);
        (void)fscanf_fn(memin, "%d", &v);
    }
    return v;
}

static int open_close(void)
{
    FILE *f = fopen_fn("/dev/null", "w");
    return f ? fclose_fn(f) : -1;
}

static int mem_open_close(void)
{
    FILE *f = fmemopen_fn(buf, sizeof buf, "w");
    return f ? fclose_fn(f) : -1;
}

static void out(const char *name, const char *s)
{
    fprintf(stderr, "out\t%s\t%s\n", name, s);
}

int main(void)
{
    FILE *f = fopen("/dev/null", "w");
    FILE *wf = fopen("/dev/null", "w");
    static char fbuf[8192], wfbuf[8192];
    if (!f || !wf)
        return 1;
    setvbuf(f, fbuf, _IOFBF, sizeof fbuf);
    setvbuf(wf, wfbuf, _IOFBF, sizeof wfbuf);
    int nullfd = open("/dev/null", O_WRONLY);
    memcpy(longin, "12345 ", 6);
    memset(longin + 6, 'x', sizeof longin - 7);
    for (size_t k = 0; k + 7 < sizeof numbers; k += 6)
        memcpy(numbers + k, "12345\n", 6);
    memin = fmemopen(numbers, strlen(numbers), "r");
    double d = 3.14159265358979;
    int iv = 0, iv2 = 0;
    double dv = 0;
    char sv[64];

    /* printf family: tier pairs (same output, different libniji tier). */
    snprintf_fn(buf, sizeof buf, "%d", 123456); out("snprintf_d", buf);
    ROW("snprintf_d", 200000, snprintf_fn(buf, sizeof buf, "%d", (int)i * 7919));
    snprintf_fn(buf, sizeof buf, "%1$d", 123456); out("snprintf_pos_d", buf);
    ROW("snprintf_pos_d", 200000, snprintf_fn(buf, sizeof buf, "%1$d", (int)i * 7919));
    ROW("snprintf_02d", 200000, snprintf_fn(buf, sizeof buf, "%02d", (int)(i & 63)));
    snprintf_fn(buf, sizeof buf, "%.2d|%02d", 7, 7); out("snprintf_dot2d", buf);
    ROW("snprintf_dot2d", 200000, snprintf_fn(buf, sizeof buf, "%.2d", (int)(i & 63)));
    ROW("snprintf_x", 200000, snprintf_fn(buf, sizeof buf, "%x", (unsigned)i * 7919u));
    ROW("snprintf_o", 200000, snprintf_fn(buf, sizeof buf, "%o", (unsigned)i * 7919u));
    snprintf_fn(buf, sizeof buf, "%p", (void *)buf); out("snprintf_p_len", buf[0] == '0' ? "0x..." : buf);
    ROW("snprintf_p", 200000, snprintf_fn(buf, sizeof buf, "%p", (void *)(buf + (i & 7))));
    ROW("snprintf_s", 200000, snprintf_fn(buf, sizeof buf, "%s", "/usr/lib/x86_64-linux-gnu"));
    ROW("snprintf_10s", 200000, snprintf_fn(buf, sizeof buf, "%-30s", "/usr/lib/x86_64-linux-gnu"));
    ROW("snprintf_dot100s", 200000, snprintf_fn(buf, sizeof buf, "%.100s", "/usr/lib/x86_64-linux-gnu"));
    ROW("snprintf_starprec_s", 200000, snprintf_fn(buf, sizeof buf, "%.*s", 12, "/usr/lib/x86_64-linux-gnu"));
    ROW("snprintf_8d", 100000, snprintf_fn(buf, sizeof buf, "%d %d %d %d %d %d %d %d", 1, 22, 333, 4444, 55555, (int)i, 7, 8));
    snprintf_fn(buf, sizeof buf, "%d %d %d %d %d %d %d %d %d", 1, 22, 333, 4444, 55555, 6, 7, 8, 9); out("snprintf_9d", buf);
    ROW("snprintf_9d", 100000, snprintf_fn(buf, sizeof buf, "%d %d %d %d %d %d %d %d %d", 1, 22, 333, 4444, 55555, (int)i, 7, 8, 9));
    ROW("snprintf_lld", 200000, snprintf_fn(buf, sizeof buf, "%lld", (long long)i * 1000000007LL));
    /* floating */
    snprintf_fn(buf, sizeof buf, "%.2f %e %g %.17g %a %Lf", d, d, d, d, d, (long double)d); out("snprintf_floats", buf);
    ROW("snprintf_f2", 100000, snprintf_fn(buf, sizeof buf, "%.2f", d + (double)(i & 15)));
    ROW("snprintf_pos_f2", 100000, snprintf_fn(buf, sizeof buf, "%1$.2f", d + (double)(i & 15)));
    ROW("snprintf_f3", 100000, snprintf_fn(buf, sizeof buf, "%.3f", d + (double)(i & 15)));
    ROW("snprintf_e", 100000, snprintf_fn(buf, sizeof buf, "%e", d + (double)(i & 15)));
    ROW("snprintf_g", 100000, snprintf_fn(buf, sizeof buf, "%g", d + (double)(i & 15)));
    ROW("snprintf_g17", 100000, snprintf_fn(buf, sizeof buf, "%.17g", d + (double)(i & 15)));
    ROW("snprintf_a", 100000, snprintf_fn(buf, sizeof buf, "%a", d + (double)(i & 15)));
    ROW("snprintf_Lf", 100000, snprintf_fn(buf, sizeof buf, "%Lf", (long double)d + (long double)(i & 15)));
    ROW("snprintf_f_1e300", 20000, snprintf_fn(buf, sizeof buf, "%f", 1e300));
    strfromd_fn(buf, sizeof buf, "%g", d); out("strfromd_g", buf);
    ROW("strfromd_g", 100000, strfromd_fn(buf, sizeof buf, "%g", d + (double)(i & 15)));
    ROW("strfromd_g17", 100000, strfromd_fn(buf, sizeof buf, "%.17g", d + (double)(i & 15)));
    /* destinations */
    ROW("fprintf_d", 200000, fprintf_fn(f, "%d\n", (int)i * 7919));
    ROW("fprintf_pos_d", 200000, fprintf_fn(f, "%1$d\n", (int)i * 7919));
    ROW("fprintf_starprec_s", 200000, fprintf_fn(f, "%.*s\n", 12, "/usr/lib/x86_64-linux-gnu"));
    ROW("fprintf_f2", 100000, fprintf_fn(f, "%.2f\n", d + (double)(i & 15)));
    ROW("dprintf_d", 50000, dprintf_fn(nullfd, "%d\n", (int)i * 7919));
    ROW("asprintf_d", 100000, asp(i));
    swprintf_fn(wbuf, 128, L"%d %ls", 42, L"abc"); fprintf(stderr, "out\tswprintf\t%ls\n", wbuf);
    ROW("swprintf_d", 100000, swprintf_fn(wbuf, 128, L"%d", (int)i * 7919));
    ROW("swprintf_ls", 100000, swprintf_fn(wbuf, 128, L"%ls", L"/usr/lib/x86_64-linux-gnu"));
    ROW("fwprintf_d", 100000, fwprintf_fn(wf, L"%d\n", (int)i * 7919));
    strfmon_fn(buf, sizeof buf, "%n", 1234.56); out("strfmon_n", buf);
    ROW("strfmon_n", 100000, strfmon_fn(buf, sizeof buf, "%n", 1234.56 + (double)(i & 15)));
    ROW("strfmon_i", 100000, strfmon_fn(buf, sizeof buf, "%=*#10.2i", 1234.56 + (double)(i & 15)));

    /* parse family */
    ROW("strtol_5", 200000, strtol_fn("12345", NULL, 10));
    ROW("strtoul_hex", 200000, (long)strtoul_fn("0x1f3a7", NULL, 16));
    ROW("strtol_long_tail", 200000, strtol_fn(longin, NULL, 10));
    ROW("strtod_pi", 200000, (long)strtod_fn("3.14159265358979", NULL));
    ROW("strtod_short", 200000, (long)strtod_fn("2.5", NULL));
    ROW("strtod_1e300", 100000, (long)strtod_fn("1e300", NULL));
    ROW("strtod_long_tail", 200000, (long)strtod_fn(longin, NULL));
    ROW("strtof_pi", 200000, (long)strtof_fn("3.14159", NULL));
    sscanf_fn("12345", "%d", &iv); snprintf(sv, sizeof sv, "%d", iv); out("sscanf_d", sv);
    ROW("sscanf_d", 200000, (sscanf_fn("12345", "%d", &iv), iv));
    ROW("sscanf_d_long_tail", 50000, (sscanf_fn(longin, "%d", &iv), iv));
    ROW("sscanf_2d", 200000, (sscanf_fn("12 345", "%d %d", &iv, &iv2), iv + iv2));
    ROW("sscanf_x", 200000, (sscanf_fn("1f3a7", "%x", (unsigned *)&iv), iv));
    sscanf_fn("3.14159265358979", "%lf", &dv); snprintf(sv, sizeof sv, "%.17g", dv); out("sscanf_lf", sv);
    ROW("sscanf_lf", 200000, (sscanf_fn("3.14159265358979", "%lf", &dv), (long)dv));
    ROW("sscanf_lf_short", 200000, (sscanf_fn("2.5", "%lf", &dv), (long)dv));
    ROW("sscanf_s", 200000, (sscanf_fn("hello world", "%63s", sv), sv[0]));
    ROW("sscanf_set", 200000, (sscanf_fn("key=value", "%63[^=]", sv), sv[0]));
    ROW("fscanf_d", 200000, fscan1());

    /* stream lifecycle */
    ROW("fopen_fclose", 20000, open_close());
    ROW("fmemopen_fclose", 50000, mem_open_close());
    fclose(f);
    fclose(wf);
    return 0;
}
