/* Timing row for libm design M3 (LIBM-LD-DD-CORE stage 1): long double E/L family and the
 * double-double prototype (expl, sinhl: x87 fadd final rounding, double division), timed.
 * Each row: 256 operands from a fixed xorshift in bench/c/cbench_libm.c's range, called through
 * one function pointer. Passes interleave the rows (pass p runs every row once), PASSES passes;
 * per row the median of cycles:u, instructions:u (one perf group) and CLOCK_MONOTONIC ns.
 * Prints: row, mode, cycles/call, ns/call, instr/call, fallback rate (prototype rows). */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fenv.h>
#include <linux/perf_event.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

void proto_init(void);
extern __thread unsigned long proto_fallbacks;
long double proto_expl(long double), proto_sinhl(long double);

#define N 256
#define REPS 200
#define PASSES 15
typedef long double (*fl1)(long double);
static long double idl(long double x) { return x; }

struct row { const char *name; fl1 f; double lo, hi; long double a[N];
             double cyc[PASSES], ns[PASSES], ins[PASSES]; unsigned long fb; };
static struct row rows[] = {
    {"loop_id", idl, -10, 10}, {"expl", expl, -10, 10}, {"P_expl", proto_expl, -10, 10},
    {"sinhl", sinhl, -10, 10}, {"P_sinhl", proto_sinhl, -10, 10},
    {"exp2l", exp2l, -10, 10}, {"exp10l", exp10l, -10, 10}, {"expm1l", expm1l, -10, 10},
    {"logl", logl, 0.01, 100}, {"log2l", log2l, 0.01, 100}, {"log10l", log10l, 0.01, 100},
    {"log1pl", log1pl, -0.9, 10}, {"coshl", coshl, -10, 10}, {"tanhl", tanhl, -10, 10},
};
#define NROWS (int)(sizeof rows / sizeof rows[0])

static unsigned long long rng = 0x9e3779b97f4a7c15ULL;
static double urand(void)
{
    rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17;
    return (double)(rng >> 11) / 9007199254740992.0;
}

static int gfd, ifd;
static long perf_open(unsigned long long cfg, int group)
{
    struct perf_event_attr pa;
    memset(&pa, 0, sizeof pa);
    pa.type = PERF_TYPE_HARDWARE; pa.size = sizeof pa; pa.config = cfg;
    pa.disabled = group < 0; pa.exclude_kernel = 1; pa.exclude_hv = 1;
    pa.read_format = PERF_FORMAT_GROUP;
    return syscall(SYS_perf_event_open, &pa, 0, -1, group, 0);
}

static volatile long double sink;
__attribute__((noinline)) static void run(struct row *r)
{
    long double s = 0;
    for (int k = 0; k < REPS; k++)
        for (int i = 0; i < N; i++) s += r->f(r->a[i]);
    sink = s;
}

static int cmpd(const void *a, const void *b) { double x = *(const double *)a, y = *(const double *)b; return x < y ? -1 : x > y; }
static double med(double *v) { qsort(v, PASSES, sizeof v[0], cmpd); return v[PASSES / 2]; }

int main(void)
{
    gfd = (int)perf_open(PERF_COUNT_HW_CPU_CYCLES, -1);
    ifd = (int)perf_open(PERF_COUNT_HW_INSTRUCTIONS, gfd);
    if (gfd < 0 || ifd < 0) { perror("perf_event_open"); return 2; }
    proto_init();
    Dl_info di;
    if (dladdr((void *)expl, &di)) printf("# libm: %s\n", di.dli_fname);
    printf("# row\tmode\tcycles/call\tns/call\tinstr/call\tfallback\n");
    int modes[2] = {FE_TONEAREST, FE_UPWARD};
    for (int mi = 0; mi < 2; mi++) {
        for (int j = 0; j < NROWS; j++) {
            struct row *r = &rows[j];
            for (int i = 0; i < N; i++) {
                double d = r->lo + (r->hi - r->lo) * urand();
                r->a[i] = (long double)d + d * 0x1p-60L * urand();
            }
            r->fb = 0;
        }
        for (int j = 0; j < NROWS; j++) { fesetround(modes[mi]); run(&rows[j]); fesetround(FE_TONEAREST); }
        for (int p = 0; p < PASSES; p++)
            for (int j = 0; j < NROWS; j++) {
                struct row *r = &rows[j];
                if (getenv("ROWS") && !strstr(getenv("ROWS"), r->name)) continue;
                unsigned long fb0 = proto_fallbacks;
                struct timespec t0, t1;
                unsigned long long v[3];
                fesetround(modes[mi]);
                ioctl(gfd, PERF_EVENT_IOC_RESET, PERF_IOC_FLAG_GROUP);
                clock_gettime(CLOCK_MONOTONIC, &t0);
                ioctl(gfd, PERF_EVENT_IOC_ENABLE, PERF_IOC_FLAG_GROUP);
                run(r);
                ioctl(gfd, PERF_EVENT_IOC_DISABLE, PERF_IOC_FLAG_GROUP);
                clock_gettime(CLOCK_MONOTONIC, &t1);
                fesetround(FE_TONEAREST);
                if (read(gfd, v, sizeof v) != sizeof v) return 3;
                double calls = (double)REPS * N;
                r->cyc[p] = v[1] / calls; r->ins[p] = v[2] / calls;
                r->ns[p] = ((t1.tv_sec - t0.tv_sec) * 1e9 + (t1.tv_nsec - t0.tv_nsec)) / calls;
                r->fb += proto_fallbacks - fb0;
            }
        for (int j = 0; j < NROWS; j++) {
            struct row *r = &rows[j];
            printf("%-10s\t%s\t%8.1f\t%8.2f\t%8.1f\t%.5f\n", r->name, modes[mi] == FE_TONEAREST ? "RN" : "RU",
                   med(r->cyc), med(r->ns), med(r->ins), (double)r->fb / ((double)PASSES * REPS * N));
        }
    }
    return 0;
}
