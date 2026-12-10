/* STRTOL-ON-READ-INTEGER: per-call user instructions of the strto* integer rows and scanf's
 * integer rows, libniji (static, bench link line) vs the host C library (dynamic). Each row calls
 * through a volatile pointer; with CBENCH_COUNTERS=1 each row prints a `ctr` line
 * (bench/c/cbench_counters.h). Each row's value and end offset are printed once (`out` lines) so
 * both libraries' results can be compared. Row set and ROW macro follow
 * docs/plans/STDIO-ENGINE-DESIGN-ANALYSIS/stdio_family.c (strtol_5, strtoul_hex, sscanf_* are
 * the same calls). */
#undef _FORTIFY_SOURCE
#define _GNU_SOURCE
#include <errno.h>
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include "cbench_counters.h"

static volatile long sink;

#define ROW(name, iters, expr)                                                     \
    do {                                                                           \
        ctr_begin();                                                               \
        for (int round = 0; round < 3; round++) {                                  \
            long acc = 0;                                                          \
            for (long i = 0; i < (iters); i++)                                     \
                acc += (long)(expr);                                               \
            sink = acc;                                                            \
        }                                                                          \
        ctr_end(name, 3.0 * (double)(iters));                                      \
    } while (0)

static long (*volatile strtol_fn)(const char *, char **, int) = strtol;
static long long (*volatile strtoll_fn)(const char *, char **, int) = strtoll;
static unsigned long (*volatile strtoul_fn)(const char *, char **, int) = strtoul;
static intmax_t (*volatile strtoimax_fn)(const char *, char **, int) = strtoimax;
static long (*volatile wcstol_fn)(const wchar_t *, wchar_t **, int) = wcstol;
static int (*volatile sscanf_fn)(const char *, const char *, ...) = sscanf;

static char longin[4200];
static char hexin[4200];
static wchar_t wlongin[1100];
static char *endp;

static void outl(const char *name, const char *s, long v, int base)
{
    errno = 0;
    char *e = NULL;
    long r = strtol(s, &e, base);
    fprintf(stderr, "out\t%s\t%ld\t%td\terrno=%d\n", name, r, e - s, errno);
    (void)v;
}

static void outu(const char *name, const char *s, int base)
{
    errno = 0;
    char *e = NULL;
    unsigned long r = strtoul(s, &e, base);
    fprintf(stderr, "out\t%s\t%lu\t%td\terrno=%d\n", name, r, e - s, errno);
}

int main(void)
{
    memcpy(longin, "12345 ", 6);
    memset(longin + 6, 'x', sizeof longin - 7);
    memcpy(hexin, "0x1f3a7 ", 8);
    memset(hexin + 8, 'x', sizeof hexin - 9);
    for (unsigned k = 0; k + 1 < sizeof wlongin / sizeof wlongin[0]; k++)
        wlongin[k] = k < 5 ? L"12345"[k] : (k == 5 ? L' ' : L'x');
    int iv = 0, iv2 = 0;
    long lv = 0;

    static const char *const ltexts[][2] = {
        {"strtol_5", "12345"}, {"strtol_neg", "-12345"}, {"strtol_space", "  12345"},
        {"strtol_hex0", "0x1f3a7"}, {"strtol_19", "1234567890123456789"},
        {"strtol_ovf", "99999999999999999999"}, {"strtol_end", "12345 rest"},
        {"strtoll_oct0", "0755"}, {"strtol_bare0x", "0xg"}, {"strtol_none", "abc"},
    };
    static const int lbases[] = {10, 10, 10, 0, 10, 10, 10, 0, 0, 10};
    for (unsigned k = 0; k < sizeof lbases / sizeof lbases[0]; k++)
        outl(ltexts[k][0], ltexts[k][1], 0, lbases[k]);
    outu("strtoul_hex", "0x1f3a7", 16);
    outu("strtoul_dec", "4000000000", 10);
    outu("strtoul_neg", "-5", 10);
    outu("strtoul_ovf", "999999999999999999999", 10);
    outu("strtoul_long_tail", longin, 10);
    outl("strtol_hex_tail", hexin, 0, 0);
    outu("strtoul_hex_tail", hexin, 16);

    ROW("strtol_5", 200000, strtol_fn("12345", NULL, 10));
    ROW("strtol_neg", 200000, strtol_fn("-12345", NULL, 10));
    ROW("strtol_space", 200000, strtol_fn("  12345", NULL, 10));
    ROW("strtol_hex0", 200000, strtol_fn("0x1f3a7", NULL, 0));
    ROW("strtol_19", 200000, strtol_fn("1234567890123456789", NULL, 10));
    ROW("strtol_ovf", 200000, strtol_fn("99999999999999999999", NULL, 10));
    ROW("strtol_end", 200000, (strtol_fn("12345 rest", &endp, 10), endp[0]));
    ROW("strtol_long_tail", 200000, strtol_fn(longin, NULL, 10));
    ROW("strtoll_oct0", 200000, strtoll_fn("0755", NULL, 0));
    ROW("strtoimax_5", 200000, strtoimax_fn("12345", NULL, 10));
    ROW("strtoul_hex", 200000, (long)strtoul_fn("0x1f3a7", NULL, 16));
    ROW("strtoul_dec", 200000, (long)strtoul_fn("4000000000", NULL, 10));
    ROW("strtoul_neg", 200000, (long)strtoul_fn("-5", NULL, 10));
    ROW("strtoul_ovf", 200000, (long)strtoul_fn("999999999999999999999", NULL, 10));
    ROW("wcstol_5", 200000, wcstol_fn(L"12345", NULL, 10));
    ROW("wcstol_long_tail", 200000, wcstol_fn(wlongin, NULL, 10));
    ROW("strtoul_long_tail", 200000, (long)strtoul_fn(longin, NULL, 10));
    ROW("strtol_hex_tail", 200000, strtol_fn(hexin, NULL, 0));
    ROW("strtoul_hex_tail", 200000, (long)strtoul_fn(hexin, NULL, 16));
    ROW("sscanf_d", 200000, (sscanf_fn("12345", "%d", &iv), iv));
    ROW("sscanf_d_long_tail", 50000, (sscanf_fn(longin, "%d", &iv), iv));
    ROW("sscanf_2d", 200000, (sscanf_fn("12 345", "%d %d", &iv, &iv2), iv + iv2));
    ROW("sscanf_x", 200000, (sscanf_fn("1f3a7", "%x", (unsigned *)&iv), iv));
    ROW("sscanf_i_hex", 200000, (sscanf_fn("0x1f3a7", "%i", &iv), iv));
    ROW("sscanf_ld_neg", 200000, (sscanf_fn("-1234567", "%ld", &lv), lv));
    return 0;
}
