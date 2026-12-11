/* tailcost: instructions per call of a function whose work needs only the head of its input, at three
 * lengths of what follows that head (PERF-PATTERN-AUDIT). A per-call cost that grows with the tail is
 * a whole-input measure (or a scan) the result never needed. Counts user-mode instructions with
 * perf_event_open on this process; prints `row<TAB>tail<TAB>instr/call`. Built twice: against the
 * host's C library (dynamic) and against libniji's libc.a (static), same source and flags. */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <fnmatch.h>
#include <locale.h>
#include <inttypes.h>
#include <linux/perf_event.h>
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
static char buf[MAXT + 256];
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

static long long now(void) {
    long long v = 0;
    if (read(ctr, &v, sizeof v) != (ssize_t)sizeof v) return -1;
    return v;
}

/* One row: set-up (outside the count), then ITERS calls. */
typedef void (*setup_fn)(int tail);
typedef void (*call_fn)(void);
struct row { const char *name; setup_fn setup; call_fn call; };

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

static void c_none(void) { sink = 0; }
static void c_strtol(void) { sink = strtol(buf, NULL, 10); }
static void c_strtoul(void) { sink = (long)strtoul(buf, NULL, 10); }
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
static const time_t t0;
static int icmp(const void *a, const void *b) { return *(const int *)a - *(const int *)b; }
static char big[8192];
static void c_snprintf_big(void) { sink = snprintf(big, sizeof big, buf, 42); }
static long atom;
static void c_atomic(void) { __atomic_fetch_add(&atom, 1, __ATOMIC_RELAXED); }
static void c_malloc64(void) { void *p = malloc(64); sink = (long)p; free(p); }
static void c_malloc256k(void) { void *p = malloc(256 << 10); sink = (long)p; free(p); }
static void c_realloc(void) { void *p = malloc(16); p = realloc(p, 4000); sink = (long)p; free(p); }
static void c_rand(void) { sink = rand(); }
static void c_random(void) { sink = random(); }
static FILE *mf;
static char mbuf[1 << 16];
static void c_fputc(void) { if (ftell(mf) > 60000) rewind(mf); sink = fputc('x', mf); }
static void c_getc(void) { int c = getc(mf); if (c == EOF) rewind(mf); sink = c; }
static void c_fgets(void) { if (!fgets(dst, sizeof dst, mf)) rewind(mf); sink = dst[0]; }
static void s_mf(int t) { (void)t; if (!mf) { memset(mbuf, 'a', sizeof mbuf); for (size_t i = 40; i < sizeof mbuf; i += 41) mbuf[i] = '\n'; mf = fmemopen(mbuf, sizeof mbuf, "r+"); } rewind(mf); }
static void c_sprintf_d(void) { sink = sprintf(dst, "%d", 12345); }
static void c_setlocale_q(void) { sink = (long)setlocale(LC_ALL, NULL); }
static void c_strerror(void) { sink = (long)strerror(2); }
static void c_gmtime_r(void) { sink = (long)gmtime_r(&t0, &tmv); }
static void c_qsort(void) { static int a[8] = {5, 3, 7, 1, 8, 2, 6, 4}; static int b[8]; memcpy(b, a, sizeof a); qsort(b, 8, sizeof b[0], icmp); sink = b[0]; }
static void c_getenv(void) { sink = (long)getenv("PPA_NOT_SET"); }
static void c_localtime(void) { sink = (long)localtime_r(&t0, &tmv); }
static void c_mktime(void) { tmv.tm_year = 124; tmv.tm_mon = 0; tmv.tm_mday = 2; tmv.tm_hour = 3; tmv.tm_isdst = -1; sink = (long)mktime(&tmv); }
static void c_strftime(void) { sink = (long)strftime(dst, sizeof dst, "%Y", &tmv); }

static const struct row rows[] = {
    {"none", s_none, c_none},
    {"strtol", s_num, c_strtol},
    {"strtoul", s_num, c_strtoul},
    {"strtoul_hex", s_hex, c_strtoul16},
    {"strtoull", s_num, c_strtoull},
    {"strtoimax", s_num, c_strtoimax},
    {"atoi", s_num, c_atoi},
    {"atol", s_num, c_atol},
    {"strtod", s_flt, c_strtod},
    {"strtof", s_flt, c_strtof},
    {"atof", s_flt, c_atof},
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

/* Fixed-input rows, counted in both modes: per-call set-up and single-thread synchronisation. */
static const struct row lrows[] = {
    {"calib_one_locked_add", s_none, c_atomic},
    {"malloc_free_64", s_none, c_malloc64},
    {"malloc_free_256k", s_none, c_malloc256k},
    {"malloc_realloc_free", s_none, c_realloc},
    {"rand", s_none, c_rand},
    {"random", s_none, c_random},
    {"fputc_mem", s_mf, c_fputc},
    {"getc_mem", s_mf, c_getc},
    {"fgets_mem", s_mf, c_fgets},
    {"sprintf_d", s_none, c_sprintf_d},
    {"setlocale_query", s_none, c_setlocale_q},
    {"strerror", s_none, c_strerror},
    {"gmtime_r", s_none, c_gmtime_r},
    {"localtime_r", s_none, c_localtime},
    {"qsort_8", s_none, c_qsort},
};

static long long count_row(const struct row *r, int tail) {
    long long best = -1;
    r->setup(tail);
    for (int rep = 0; rep < 3; rep++) {
        r->call(); /* warm */
        long long a = now();
        for (int i = 0; i < ITERS; i++) r->call();
        long long b = now();
        if (best < 0 || b - a < best) best = b - a;
    }
    return best;
}

int main(int argc, char **argv) {
    struct perf_event_attr at;
    memset(&at, 0, sizeof at);
    at.size = sizeof at;
    at.type = PERF_TYPE_HARDWARE;
    at.config = PERF_COUNT_HW_INSTRUCTIONS;
    /* TC_RAW=<hex>: count that raw PMU event instead, over the fixed rows only (locked operations). */
    const char *raw = getenv("TC_RAW");
    if (raw) {
        at.type = PERF_TYPE_RAW;
        at.config = strtoull(raw, NULL, 16);
    }
    at.exclude_kernel = 1;
    at.exclude_hv = 1;
    ctr = (int)syscall(SYS_perf_event_open, &at, 0, -1, -1, 0);
    if (ctr < 0) { fputs("tailcost: perf_event_open failed\n", stderr); return 2; }
    const char *only = argc > 1 ? argv[1] : NULL;
    static const int tails[] = {0, 200, 4000};
    long long base = count_row(&rows[0], 0);
    for (size_t k = 0; k < sizeof lrows / sizeof lrows[0]; k++) {
        long long v = count_row(&lrows[k], 0);
        printf("fixed:%s\t0\t%.2f\n", lrows[k].name, (double)(v - base) / ITERS);
    }
    if (raw) return 0;
    for (size_t k = 1; k < sizeof rows / sizeof rows[0]; k++) {
        if (only && !strstr(only, rows[k].name)) continue;
        for (size_t j = 0; j < 3; j++) {
            long long v = count_row(&rows[k], tails[j]);
            printf("%s\t%d\t%.1f\n", rows[k].name, tails[j], (double)(v - base) / ITERS);
        }
    }
    /* Environment size: the tail is the number of extra entries (pattern c, per-call re-reads). */
    static const struct row erows[] = {
        {"getenv_missing", s_none, c_getenv},
        {"localtime_r", s_none, c_localtime},
        {"mktime", s_none, c_mktime},
        {"strftime_Y", s_none, c_strftime},
    };
    static const int envs[] = {0, 50, 500};
    int have = 0;
    for (size_t j = 0; j < 3; j++) {
        for (; have < envs[j]; have++) {
            char k[32], v[80];
            snprintf(k, sizeof k, "PPA_VAR_%04d", have);
            snprintf(v, sizeof v, "/usr/local/some/fairly/long/value/number/%04d", have);
            setenv(k, v, 1);
        }
        for (size_t k = 0; k < sizeof erows / sizeof erows[0]; k++) {
            if (only && !strstr(only, erows[k].name)) continue;
            long long v = count_row(&erows[k], 0);
            printf("env:%s\t%d\t%.1f\n", erows[k].name, envs[j], (double)(v - base) / ITERS);
        }
    }
    return 0;
}
