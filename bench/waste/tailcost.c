/* tailcost: the counted program of `cargo xtask waste-counts` (PRECHECK-WASTE-CHECKS; built from the harness of
 * PERF-PATTERN-AUDIT). Two measures, both counted with perf_event_open on this process, user mode only, the
 * minimum of 3 rounds of ITERS calls, the empty call's count subtracted:
 *
 *   tailcost tail        instructions per call of a function whose result needs only the head of its input, with
 *                        a tail of T = 0 and T = 4000 units after that head (`tail<TAB>row<TAB>T<TAB>instr`), and
 *                        T = 1 for the rows marked from1. A cost that grows with the tail is a whole-input measure
 *                        or a scan the result never needed.
 *                        Then the run rows (`run<TAB>row<TAB>T<TAB>instr`, T = 4000 and T = 100000, RUN_ITERS calls):
 *                        the result needs every unit of a run of T + 1 digits or T spaces, so the cost is linear
 *                        at best; instructions per unit from T = 4000 to T = 100000 above the row's limit is cost
 *                        that grows faster than linear (an engine re-reading what it read).
 *   tailcost lock <hex> the raw PMU event <hex> (a locked-operation counter) per call of the fixed single-thread
 *                        rows (`lock<TAB>row<TAB>count`), after the calibration row: one locked add per call
 *                        (`calib<TAB>count`; the counter is trusted only when it reads 1.00 +- 0.05).
 *
 * Built against libniji's libc.a (static, the conformance link line) by the check, and against the host C library
 * by `cargo xtask waste-counts --reference` (the reference slopes the fixing briefs aim for). Exit 2: no counter. */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <fnmatch.h>
#include <inttypes.h>
#include <linux/perf_event.h>
#include <locale.h>
#include <netinet/ether.h>
#include <netinet/in.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>
#include <wchar.h>

#define MAXT 4096
#define ITERS 2000
#define RUNT 100000
#define RUN_ITERS 2
static char buf[MAXT + 256];
static char rbuf[RUNT + 8];
static wchar_t rwbuf[RUNT + 8];
static char buf2[MAXT + 256];
static wchar_t wbuf[MAXT + 256];
static wchar_t wbuf2[MAXT + 256];
static char dst[64];
static volatile long sink;
static int ctr = -1;

static void fill(char *b, const char *head, int tail) {
    size_t h = strlen(head);
    memcpy(b, head, h);
    static const char lorem[] = ",lorem ipsum dolor sit amet consectetur adipiscing elit";
    for (int i = 0; i < tail; i++) b[h + i] = lorem[i % (sizeof lorem - 1)];
    b[h + tail] = 0;
}
static void wfill(wchar_t *w, const char *head, int tail) {
    fill(buf2, head, tail);
    size_t n = strlen(buf2);
    for (size_t i = 0; i <= n; i++) w[i] = (unsigned char)buf2[i];
}

/* The count so far. A read that is short, or of a counter that did not run the whole time it was enabled (not
   scheduled, or multiplexed with other events), ends the program with status 3: never a wrong count. */
static long long now(void) {
    unsigned long long v[3] = {0, 0, 0}; /* value, time enabled, time running */
    if (read(ctr, v, sizeof v) != (ssize_t)sizeof v || v[1] != v[2]) {
        fputs("tailcost: the counter could not be read whole (not scheduled or multiplexed)\n", stderr);
        exit(3);
    }
    return (long long)v[0];
}

/* One row: set-up (outside the count), then ITERS calls. */
typedef void (*setup_fn)(int tail);
typedef void (*call_fn)(void);
/* from1: the row also counts T = 1; its tail is judged from T = 1 and T = 0 has its own bound (`t0` limits). */
struct row { const char *name; setup_fn setup; call_fn call; int from1; };

static char *p_tok;
static struct tm tmv;
static struct in_addr ia;

static void s_num(int t) { fill(buf, "12345", t); }
static void s_hex(int t) { fill(buf, "0x7fff", t); }
static void s_flt(int t) { fill(buf, "1.5", t); }
static void s_a64(int t) { fill(buf, "abc", t); }
static void s_wnum(int t) { wfill(wbuf, "12345", t); }
static void s_wflt(int t) { wfill(wbuf, "1.5", t); }
static void s_date(int t) { fill(buf, "2024-01-02", t); }
static void s_ip(int t) { fill(buf, "10.1.2.3 ", t); }
static void s_eth(int t) { fill(buf, "01:02:03:04:05:06", t); }
static void s_ab(int t) { fill(buf, "abXab", t); }
static void s_tok(int t) { fill(buf, "ab cd", t); }
static void s_two(int t) { fill(buf, "a1", t); fill(buf2, "b1", t); }
static void s_wtwo(int t) { wfill(wbuf, "a1", t); wfill(wbuf2, "b1", t); }
static void s_wab(int t) { wfill(wbuf, "abXab", t); }
static void s_fmt(int t) { fill(buf, "%d", t); }
static void s_none(int t) { (void)t; }
/* A run: t units of `lead`, then `end`, in rbuf and widened into rwbuf. */
static void run(char lead, int t, const char *end) {
    size_t e = strlen(end);
    memset(rbuf, lead, (size_t)t);
    memcpy(rbuf + t, end, e + 1);
    for (size_t i = 0; i <= (size_t)t + e; i++) rwbuf[i] = (unsigned char)rbuf[i];
}
static void s_rdigits(int t) { run('1', t, "1"); }
static void s_rspflt(int t) { run(' ', t, "1.5"); }
static void s_rspnum(int t) { run(' ', t, "12345"); }

static void c_none(void) { sink = 0; }
static void c_strtol(void) { sink = strtol(buf, NULL, 10); }
/* _GNU_SOURCE sends strtoul to its C23 entry; the strtoul row counts the C99 entry its exports name, strtoul_hex
 * the C23 one. */
extern unsigned long strtoul_c99(const char *, char **, int) __asm__("strtoul");
static void c_strtoul(void) { sink = (long)strtoul_c99(buf, NULL, 10); }
static void c_strtoul16(void) { sink = (long)strtoul(buf, NULL, 16); }
static void c_strtoull(void) { sink = (long)strtoull(buf, NULL, 10); }
static void c_strtoimax(void) { sink = (long)strtoimax(buf, NULL, 10); }
static void c_atoi(void) { sink = atoi(buf); }
static void c_atol(void) { sink = atol(buf); }
static void c_strtod(void) { sink = (long)strtod(buf, NULL); }
static void c_strtof(void) { sink = (long)strtof(buf, NULL); }
static void c_atof(void) { sink = (long)atof(buf); }
static void c_a64l(void) { sink = a64l(buf); }
static void c_sscanf(void) { int v = 0; sink = sscanf(buf, "%d", &v) + v; }
static void c_wcstol(void) { sink = wcstol(wbuf, NULL, 10); }
static void c_wcstoul(void) { sink = (long)wcstoul(wbuf, NULL, 10); }
static void c_wcstod(void) { sink = (long)wcstod(wbuf, NULL); }
static void c_strptime(void) { sink = (long)strptime(buf, "%Y-%m-%d", &tmv); }
static void c_inet_aton(void) { sink = inet_aton(buf, &ia); }
static void c_inet_addr(void) { sink = (long)inet_addr(buf); }
static void c_ether_aton(void) { sink = (long)ether_aton(buf); }
static void c_strspn(void) { sink = (long)strspn(buf, "ab"); }
static void c_strcspn(void) { sink = (long)strcspn(buf, "X"); }
static void c_strpbrk(void) { sink = (long)strpbrk(buf, "X"); }
static void c_strstr(void) { sink = (long)strstr(buf, "bX"); }
static void c_strcasestr(void) { sink = (long)strcasestr(buf, "bx"); }
static void c_strtok_r(void) { char *save; sink = (long)strtok_r(buf, " ", &save); buf[2] = ' '; }
static void c_strsep(void) { p_tok = buf; sink = (long)strsep(&p_tok, " "); buf[2] = ' '; }
static void c_strncat(void) { dst[0] = 0; sink = (long)strncat(dst, buf, 3); }
static void c_strcmp(void) { sink = strcmp(buf, buf2); }
static void c_strcoll(void) { sink = strcoll(buf, buf2); }
static void c_strverscmp(void) { sink = strverscmp(buf, buf2); }
static void c_strcasecmp(void) { sink = strcasecmp(buf, buf2); }
static void c_fnmatch(void) { sink = fnmatch("b*", buf, 0); }
static void c_wcscmp(void) { sink = wcscmp(wbuf, wbuf2); }
static void c_wcschr(void) { sink = (long)wcschr(wbuf, L'X'); }
static void c_wcsspn(void) { sink = (long)wcsspn(wbuf, L"ab"); }
static void c_wcsstr(void) { sink = (long)wcsstr(wbuf, L"bX"); }
static void c_wcscoll(void) { sink = wcscoll(wbuf, wbuf2); }
static void c_snprintf(void) { sink = snprintf(dst, 8, buf, 42); }
static void c_rstrtod(void) { sink = (long)strtod(rbuf, NULL); }
static void c_rwcstod(void) { sink = (long)wcstod(rwbuf, NULL); }
static void c_rwcstol(void) { sink = wcstol(rwbuf, NULL, 10); }
static char big[8192];
static void c_snprintf_big(void) { sink = snprintf(big, sizeof big, buf, 42); }

static long atom;
static void c_atomic(void) { __atomic_fetch_add(&atom, 1, __ATOMIC_RELAXED); }
static void c_malloc64(void) { void *p = malloc(64); sink = (long)p; free(p); }
static void c_malloc256k(void) { void *p = malloc(256 << 10); sink = (long)p; free(p); }
static void c_rand(void) { sink = rand(); }
static FILE *mf;
static char mbuf[1 << 16];
static void c_fputc(void) { if (ftell(mf) > 60000) rewind(mf); sink = fputc('x', mf); }
static void c_getc(void) { int c = getc(mf); if (c == EOF) rewind(mf); sink = c; }
static void s_mf(int t) { (void)t; if (!mf) { memset(mbuf, 'a', sizeof mbuf); for (size_t i = 40; i < sizeof mbuf; i += 41) mbuf[i] = '\n'; mf = fmemopen(mbuf, sizeof mbuf, "r+"); } rewind(mf); }
static void c_sprintf_d(void) { sink = sprintf(dst, "%d", 12345); }
static void c_setlocale_q(void) { sink = (long)setlocale(LC_ALL, NULL); }
static void c_strerror(void) { sink = (long)strerror(2); }
static const time_t t0;
static void c_localtime(void) { sink = (long)localtime_r(&t0, &tmv); }

/* Tail rows: the row name is the key of bench/waste/limits.tsv. */
static const struct row rows[] = {
    {"strtol", s_num, c_strtol, 1},
    {"strtoul", s_num, c_strtoul, 1},
    {"strtoul_hex", s_hex, c_strtoul16, 1},
    {"strtoull", s_num, c_strtoull, 1},
    {"strtoimax", s_num, c_strtoimax, 1},
    {"atoi", s_num, c_atoi, 1},
    {"atol", s_num, c_atol, 1},
    {"strtod", s_flt, c_strtod, 1},
    {"strtof", s_flt, c_strtof, 1},
    {"atof", s_flt, c_atof, 1},
    {"a64l", s_a64, c_a64l},
    {"sscanf_d", s_num, c_sscanf},
    {"wcstol", s_wnum, c_wcstol},
    {"wcstoul", s_wnum, c_wcstoul},
    {"wcstod", s_wflt, c_wcstod},
    {"strptime", s_date, c_strptime},
    {"inet_aton", s_ip, c_inet_aton},
    {"inet_addr", s_ip, c_inet_addr},
    {"ether_aton", s_eth, c_ether_aton},
    {"strspn", s_ab, c_strspn},
    {"strcspn", s_ab, c_strcspn},
    {"strpbrk", s_ab, c_strpbrk},
    {"strstr", s_ab, c_strstr},
    {"strcasestr", s_ab, c_strcasestr},
    {"strtok_r", s_tok, c_strtok_r},
    {"strsep", s_tok, c_strsep},
    {"strncat_3", s_ab, c_strncat},
    {"strcmp_diff0", s_two, c_strcmp},
    {"strcoll_C_diff0", s_two, c_strcoll},
    {"strverscmp_diff0", s_two, c_strverscmp},
    {"strcasecmp_diff0", s_two, c_strcasecmp},
    {"fnmatch_fail0", s_ab, c_fnmatch},
    {"wcscmp_diff0", s_wtwo, c_wcscmp},
    {"wcschr", s_wab, c_wcschr},
    {"wcsspn", s_wab, c_wcsspn},
    {"wcsstr", s_wab, c_wcsstr},
    {"wcscoll_C_diff0", s_wtwo, c_wcscoll},
    {"snprintf_fmt_tail", s_fmt, c_snprintf},
    {"snprintf_big_fmt_tail", s_fmt, c_snprintf_big},
};

/* Run rows: the row name is the key of a `run` line of bench/waste/limits.tsv. */
static const struct row runs[] = {
    {"wcstod_digits", s_rdigits, c_rwcstod},
    {"wcstod_sp", s_rspflt, c_rwcstod},
    {"wcstol_digits", s_rdigits, c_rwcstol},
    {"wcstol_sp", s_rspnum, c_rwcstol},
    {"strtod_digits", s_rdigits, c_rstrtod},
};

/* Fixed single-thread rows of the locked-operation count. */
static const struct row lrows[] = {
    {"malloc_free_64", s_none, c_malloc64},
    {"malloc_free_256k", s_none, c_malloc256k},
    {"getc_mem", s_mf, c_getc},
    {"fputc_mem", s_mf, c_fputc},
    {"sprintf_d", s_none, c_sprintf_d},
    {"strerror", s_none, c_strerror},
    {"localtime_r", s_none, c_localtime},
    {"rand", s_none, c_rand},
    {"setlocale_query", s_none, c_setlocale_q},
};

static long long count_row(const struct row *r, int tail, int iters) {
    long long best = -1;
    r->setup(tail);
    for (int rep = 0; rep < 3; rep++) {
        r->call(); /* warm */
        long long a = now();
        for (int i = 0; i < iters; i++) r->call();
        long long b = now();
        if (best < 0 || b - a < best) best = b - a;
    }
    return best;
}

int main(int argc, char **argv) {
    int lock = argc > 1 && strcmp(argv[1], "lock") == 0;
    if (argc < 2 || (!lock && strcmp(argv[1], "tail") != 0) || (lock && argc < 3)) {
        fputs("usage: tailcost tail | tailcost lock <raw event hex>\n", stderr);
        return 1;
    }
    struct perf_event_attr at;
    memset(&at, 0, sizeof at);
    at.size = sizeof at;
    at.type = PERF_TYPE_HARDWARE;
    at.config = PERF_COUNT_HW_INSTRUCTIONS;
    if (lock) {
        at.type = PERF_TYPE_RAW;
        at.config = strtoull(argv[2], NULL, 16);
    }
    at.exclude_kernel = 1;
    at.exclude_hv = 1;
    at.pinned = 1;
    at.read_format = PERF_FORMAT_TOTAL_TIME_ENABLED | PERF_FORMAT_TOTAL_TIME_RUNNING;
    ctr = (int)syscall(SYS_perf_event_open, &at, 0, -1, -1, 0);
    if (ctr < 0) { fputs("tailcost: perf_event_open failed\n", stderr); return 2; }
    static const struct row empty = {"none", s_none, c_none};
    long long base = count_row(&empty, 0, ITERS);
    if (lock) {
        static const struct row calib = {"calib_one_locked_add", s_none, c_atomic};
        printf("calib\t%.2f\n", (double)(count_row(&calib, 0, ITERS) - base) / ITERS);
        for (size_t k = 0; k < sizeof lrows / sizeof lrows[0]; k++)
            printf("lock\t%s\t%.2f\n", lrows[k].name, (double)(count_row(&lrows[k], 0, ITERS) - base) / ITERS);
        return 0;
    }
    static const int tails[] = {0, 1, 4000};
    for (size_t k = 0; k < sizeof rows / sizeof rows[0]; k++)
        for (size_t j = 0; j < 3; j++)
            if (tails[j] != 1 || rows[k].from1)
                printf("tail\t%s\t%d\t%.1f\n", rows[k].name, tails[j], (double)(count_row(&rows[k], tails[j], ITERS) - base) / ITERS);
    static const int lens[] = {4000, RUNT};
    for (size_t k = 0; k < sizeof runs / sizeof runs[0]; k++)
        for (size_t j = 0; j < 2; j++)
            printf("run\t%s\t%d\t%.1f\n", runs[k].name, lens[j], (double)count_row(&runs[k], lens[j], RUN_ITERS) / RUN_ITERS - (double)base / ITERS);
    return 0;
}
