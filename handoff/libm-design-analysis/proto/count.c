/* instructions:u per call: stock (or whichever libm.so.6 the loader finds) vs the prototypes.
 * Same operand ranges as bench/c/cbench_libm.c; 256 operands from a fixed xorshift, called through one
 * function pointer per row (so every row pays the same call), median of 5 counted passes.
 * Prints: row, mode, instr/iteration (loop included, as the cbench counters), fallback rate. */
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
#include <unistd.h>

void proto_init(void);
extern __thread unsigned long proto_fallbacks;
double proto_exp(double), proto_log(double), proto_sin(double), proto_pow(double, double);
float proto_expf_t(float), proto_expf_n(float), proto_logf_t(float), proto_logf_n(float);
float proto_sinf_t(float), proto_sinf_n(float), proto_powf_t(float, float);
long double proto_expl(long double), proto_sinhl(long double);
double idd(double);

#define N 256
#define REPS 400
static double ad[N], bd[N];
static float af[N], bf[N];
static long double al[N];
static unsigned long long rng = 0x9e3779b97f4a7c15ULL;
static double urand(void)
{
    rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17;
    return (double)(rng >> 11) / 9007199254740992.0;
}
static void fill(double lo, double hi, double lo2, double hi2)
{
    for (int i = 0; i < N; i++) {
        ad[i] = lo + (hi - lo) * urand(); bd[i] = lo2 + (hi2 - lo2) * urand();
        af[i] = (float)ad[i]; bf[i] = (float)bd[i]; al[i] = (long double)ad[i] + ad[i] * 0x1p-60L * urand();
    }
}

static int pfd;
static long long count_start(void) { ioctl(pfd, PERF_EVENT_IOC_RESET, 0); ioctl(pfd, PERF_EVENT_IOC_ENABLE, 0); return 0; }
static long long count_stop(void) { long long v; ioctl(pfd, PERF_EVENT_IOC_DISABLE, 0); if (read(pfd, &v, 8) != 8) exit(2); return v; }

static volatile double sd; static volatile float sf; static volatile long double sl;
typedef double (*fd1)(double); typedef double (*fd2)(double, double);
typedef float (*ff1)(float); typedef float (*ff2)(float, float);
typedef long double (*fl1)(long double);

__attribute__((noinline)) static void run_d1(fd1 f) { double s = 0; for (int r = 0; r < REPS; r++) for (int i = 0; i < N; i++) s += f(ad[i]); sd = s; }
__attribute__((noinline)) static void run_d2(fd2 f) { double s = 0; for (int r = 0; r < REPS; r++) for (int i = 0; i < N; i++) s += f(ad[i], bd[i]); sd = s; }
__attribute__((noinline)) static void run_f1(ff1 f) { float s = 0; for (int r = 0; r < REPS; r++) for (int i = 0; i < N; i++) s += f(af[i]); sf = s; }
__attribute__((noinline)) static void run_f2(ff2 f) { float s = 0; for (int r = 0; r < REPS; r++) for (int i = 0; i < N; i++) s += f(af[i], bf[i]); sf = s; }
__attribute__((noinline)) static void run_l1(fl1 f) { long double s = 0; for (int r = 0; r < REPS; r++) for (int i = 0; i < N; i++) s += f(al[i]); sl = s; }

static int cmpd(const void *a, const void *b) { double x = *(const double *)a, y = *(const double *)b; return x < y ? -1 : x > y; }

static void row(const char *name, int kind, void *f, int mode)
{
    double v[5];
    unsigned long fb0 = proto_fallbacks;
    for (int k = 0; k < 5; k++) {
        fesetround(mode);
        count_start();
        switch (kind) {
        case 0: run_d1((fd1)f); break;
        case 1: run_d2((fd2)f); break;
        case 2: run_f1((ff1)f); break;
        case 3: run_f2((ff2)f); break;
        default: run_l1((fl1)f); break;
        }
        long long c = count_stop();
        fesetround(FE_TONEAREST);
        v[k] = (double)c / (REPS * N);
    }
    qsort(v, 5, sizeof v[0], cmpd);
    double fbr = (double)(proto_fallbacks - fb0) / (5.0 * REPS * N);
    printf("%-14s\t%s\t%8.1f\t%.5f\n", name, mode == FE_TONEAREST ? "RN" : "RU", v[2], fbr);
}

int main(void)
{
    struct perf_event_attr pa;
    memset(&pa, 0, sizeof pa);
    pa.type = PERF_TYPE_HARDWARE; pa.size = sizeof pa; pa.config = PERF_COUNT_HW_INSTRUCTIONS;
    pa.disabled = 1; pa.exclude_kernel = 1; pa.exclude_hv = 1;
    pfd = (int)syscall(SYS_perf_event_open, &pa, 0, -1, -1, 0);
    if (pfd < 0) { perror("perf_event_open"); return 2; }
    proto_init();
    Dl_info di;
    if (dladdr((void *)exp, &di)) printf("# libm: %s\n", di.dli_fname);
    printf("# row\tmode\tinstr/iter\tfallback\n");
    int modes[2] = {FE_TONEAREST, FE_UPWARD};
    for (int mi = 0; mi < 2; mi++) {
        int m = modes[mi];
        fill(-10, 10, 0, 0);
        row("loop_id", 0, (void *)idd, m);
        row("exp", 0, (void *)exp, m); row("P_exp", 0, (void *)proto_exp, m);
        row("sin", 0, (void *)sin, m); row("P_sin", 0, (void *)proto_sin, m);
        row("expf", 2, (void *)expf, m); row("P_expf_t", 2, (void *)proto_expf_t, m); row("P_expf_n", 2, (void *)proto_expf_n, m);
        row("sinf", 2, (void *)sinf, m); row("P_sinf_t", 2, (void *)proto_sinf_t, m); row("P_sinf_n", 2, (void *)proto_sinf_n, m);
        row("expl", 4, (void *)expl, m); row("P_expl", 4, (void *)proto_expl, m);
        row("sinhl", 4, (void *)sinhl, m); row("P_sinhl", 4, (void *)proto_sinhl, m);
        fill(0.01, 100, 0, 0);
        row("log", 0, (void *)log, m); row("P_log", 0, (void *)proto_log, m);
        row("logf", 2, (void *)logf, m); row("P_logf_t", 2, (void *)proto_logf_t, m); row("P_logf_n", 2, (void *)proto_logf_n, m);
        fill(0.01, 10, -10, 10);
        row("pow", 1, (void *)pow, m); row("P_pow", 1, (void *)proto_pow, m);
        row("powf", 3, (void *)powf, m); row("P_powf_t", 3, (void *)proto_powf_t, m);
    }
    return 0;
}
