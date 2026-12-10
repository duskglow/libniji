/* EFFICIENT-BY-CONSTRUCTION prototype counts: user-space instructions per call of the
 * C-string integer entry points, one row per input shape, through a volatile function pointer
 * so the call is never folded. Built three ways by run_counts.sh (the reference library, libniji
 * at the head, libniji with proto/p1-cursor-engine.patch and proto/p4-const-literals.patch) and run
 * on the same host. The *_p4 rows open a file by a literal path (pillar 4); the rest read C text (pillars 1, 2).
 * `count` prints `row<TAB>instructions per call` (the loop's own few instructions included, the
 * same in every build; the `loop` row measures them). `count check` prints, for every entry point
 * the patch touches, value, end offset and errno on edge inputs; the run script compares the
 * reference's lines with each libniji build's. No spec clause: a measurement, not a test. */
#define _GNU_SOURCE
#include <errno.h>
#include <linux/perf_event.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/syscall.h>
#include <unistd.h>

#define CALLS 20000L

/* Explicit symbols: the same exports whatever a header would redirect a call to. */
extern long x_strtol(const char *, char **, int) __asm__("strtol");
extern long x_strtol23(const char *, char **, int) __asm__("__isoc23_strtol");
extern long long x_strtoll(const char *, char **, int) __asm__("strtoll");
extern unsigned long x_strtoul(const char *, char **, int) __asm__("strtoul");
extern unsigned long x_strtoul23(const char *, char **, int) __asm__("__isoc23_strtoul");
extern int x_atoi(const char *) __asm__("atoi");
extern long x_atol(const char *) __asm__("atol");
extern double x_strtod(const char *, char **) __asm__("strtod");
extern int x_getloadavg(double *, int) __asm__("getloadavg");
extern long x_sysconf(int) __asm__("sysconf");

static long (*volatile p_strtol)(const char *, char **, int) = x_strtol;
static long long (*volatile p_strtoll)(const char *, char **, int) = x_strtoll;
static unsigned long (*volatile p_strtoul)(const char *, char **, int) = x_strtoul;
static int (*volatile p_atoi)(const char *) = x_atoi;
static long (*volatile p_atol)(const char *) = x_atol;
static double (*volatile p_strtod)(const char *, char **) = x_strtod;
static int (*volatile p_getloadavg)(double *, int) = x_getloadavg;
static long (*volatile p_sysconf)(int) = x_sysconf;
static volatile long sink;

static int nop(const char *s) { return s[0]; }
static int (*volatile p_nop)(const char *) = nop;

static int counter(void) {
    struct perf_event_attr a;
    memset(&a, 0, sizeof a);
    a.size = sizeof a;
    a.type = PERF_TYPE_HARDWARE;
    a.config = PERF_COUNT_HW_INSTRUCTIONS;
    a.disabled = 1;
    a.exclude_kernel = 1;
    a.exclude_hv = 1;
    return (int)syscall(SYS_perf_event_open, &a, 0, -1, -1, 0);
}

static char tail200[256], tail4k[4200], tail200u[256], digits19[] = "-9223372036854775808";

#define ROW(name, expr)                                                     \
    do {                                                                    \
        for (long i = 0; i < 200; i++) sink += (long)(expr);                \
        ioctl(fd, PERF_EVENT_IOC_RESET, 0);                                 \
        ioctl(fd, PERF_EVENT_IOC_ENABLE, 0);                                \
        for (long i = 0; i < CALLS; i++) sink += (long)(expr);              \
        ioctl(fd, PERF_EVENT_IOC_DISABLE, 0);                               \
        uint64_t n = 0;                                                     \
        if (read(fd, &n, sizeof n) != (ssize_t)sizeof n) return 1;          \
        printf("%s\t%.1f\n", name, (double)n / (double)CALLS);              \
    } while (0)

static const char *const inputs[] = {"", "0", "7", "12345", "-42x", "+9 ", "abc", " 12", "-", "+", "- 5",
    "0x1f", "0X1F", "0x", "0xg", "012", "08", "0b11", "0B11", "0b", "0b2", "-0b101", "999999999999999999",
    "9999999999999999999", "9223372036854775807", "9223372036854775808", "-9223372036854775808",
    "-9223372036854775809", "18446744073709551615", "18446744073709551616", "-1", "-18446744073709551615",
    "123456789012345678z", "1.5", "\t-3", "x12", "00000000000000000000001", "-0", "5\n", " \t\n\v\f\r42",
    "\xa0" "42", "zz", "Zz", "1e5", "+-1", "  +0x7fffffffffffffff", "0x8000000000000000", "-0x8000000000000001",
    "z", "36", "0x0x1", "-0x", "  0b1", "0b1x", "0x1p3"};

static int check(void) {
    static const int bases[] = {0, 2, 8, 10, 16, 36, 1, 37, -1};
    long (*const fs[])(const char *, char **, int) = {x_strtol, x_strtol23};
    unsigned long (*const us[])(const char *, char **, int) = {x_strtoul, x_strtoul23};
    static char untouched[] = "untouched";
    for (size_t i = 0; i < sizeof inputs / sizeof *inputs; i++) {
        const char *s = inputs[i];
        for (size_t b = 0; b < sizeof bases / sizeof *bases; b++) {
            for (int f = 0; f < 2; f++) {
                char *e = untouched;
                errno = 0;
                long v = fs[f](s, &e, bases[b]);
                printf("strtol%s %zu %d %ld %td %d\n", f ? "23" : "", i, bases[b], v, e == untouched ? (ptrdiff_t)-99 : e - s, errno);
                e = untouched;
                errno = 0;
                unsigned long u = us[f](s, &e, bases[b]);
                printf("strtoul%s %zu %d %lu %td %d\n", f ? "23" : "", i, bases[b], u, e == untouched ? (ptrdiff_t)-99 : e - s, errno);
            }
        }
        printf("atoi %zu %d atol %ld\n", i, x_atoi(s), x_atol(s));
    }
    return 0;
}

int main(int argc, char **argv) {
    if (argc > 1 && strcmp(argv[1], "check") == 0) return check();
    int fd = counter();
    if (fd < 0) {
        perror("perf_event_open");
        return 2;
    }
    /* A number followed by the rest of a line (a configuration line, a header field). */
    const char *words = " seconds before the connection is dropped; see the manual for the other limits ";
    strcpy(tail200, "12345");
    while (strlen(tail200) + strlen(words) < 205) strcat(tail200, words);
    strcpy(tail200u, "8080");
    strcat(tail200u, tail200 + 5);
    memset(tail4k, 'x', sizeof tail4k - 1);
    tail4k[sizeof tail4k - 1] = 0;
    tail4k[0] = '7';
    char *e;
    ROW("loop", p_nop("1"));
    ROW("strtol_dec5", p_strtol("12345", &e, 10));
    ROW("strtol_space_dec5", p_strtol("  12345", &e, 10));
    ROW("strtol_base0_hex", p_strtol("0x7fff", &e, 0));
    ROW("strtol_hex16", p_strtol("7fff", &e, 16));
    ROW("strtol_dec5_tail200", p_strtol(tail200, &e, 10));
    ROW("strtoll_min19", p_strtoll(digits19, &e, 10));
    ROW("strtoul_dec10", p_strtoul("4294967295", &e, 10));
    ROW("strtoul_dec5_tail200", p_strtoul(tail200, &e, 10));
    ROW("strtoul_hex1_tail4k", p_strtoul(tail4k, &e, 16));
    ROW("atoi_dec5", p_atoi("12345"));
    ROW("atoi_dec4_tail200", p_atoi(tail200u));
    ROW("atoi_dec1_tail4k", p_atoi(tail4k));
    ROW("atol_dec13", p_atol("1234567890123"));
    ROW("strtod_control", p_strtod("3.14159", &e) > 3.0);
    double la[3];
    ROW("getloadavg_p4", p_getloadavg(la, 3));
    ROW("nprocs_conf_p4", p_sysconf(_SC_NPROCESSORS_CONF));
    return 0;
}
