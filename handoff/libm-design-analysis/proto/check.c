/* Accuracy of the prototypes' fast-path results (fallbacks excluded and counted) against the binary128
 * reference of q.h, in all four rounding modes, on the bench range and on a wide range per function.
 * A mismatch is a returned (non-fallback) result that differs from the correctly rounded reference. */
#define _GNU_SOURCE
#include <fenv.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "q.h"

void proto_init(void);
extern __thread unsigned long proto_fallbacks;
double proto_exp(double), proto_log(double), proto_sin(double), proto_pow(double, double);
float proto_expf_t(float), proto_logf_t(float), proto_sinf_t(float), proto_powf_t(float, float);
long double proto_expl(long double), proto_sinhl(long double);

static unsigned long long rng = 0x2545f4914f6cdd1dULL;
static double urand(void)
{
    rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17;
    return (double)(rng >> 11) / 9007199254740992.0;
}
static const int MODES[4] = {FE_TONEAREST, FE_UPWARD, FE_DOWNWARD, FE_TOWARDZERO};
static const char *MN[4] = {"RN", "RU", "RD", "RZ"};
static int qmode(int mi) { return mi == 0 ? 0 : mi == 1 ? 1 : 2; } /* RZ handled by sign below */
static int effmode(int mi, int neg) { if (mi == 3) return neg ? 1 : 2; return qmode(mi); }

enum { F_EXP, F_LOG, F_SIN, F_POW, F_EXPF, F_LOGF, F_SINF, F_POWF, F_EXPL, F_SINHL, NF };
static const char *FN[NF] = {"exp", "log", "sin", "pow", "expf", "logf", "sinf", "powf", "expl", "sinhl"};

static Q ref(int f, Q x, Q y)
{
    switch (f) {
    case F_EXP: case F_EXPF: case F_EXPL: return q_exp(x);
    case F_LOG: case F_LOGF: return q_log(x);
    case F_SIN: case F_SINF: return q_sin(x);
    case F_POW: case F_POWF: return q_pow(x, y);
    default: return q_sinh(x);
    }
}

static void draw(int f, int wide, long double *x, long double *y)
{
    double u = urand(), v = urand();
    switch (f) {
    case F_EXP: case F_EXPF: case F_EXPL: case F_SINHL:
        *x = wide ? (f == F_EXPF ? -87 + 174 * u : -600 + 1200 * u) : -10 + 20 * u; break;
    case F_LOG: case F_LOGF: *x = wide ? exp2(-120 + 240 * u) : 0.01 + 99.99 * u; break;
    case F_SIN: case F_SINF: *x = wide ? -1000 + 2000 * u : -10 + 20 * u; break;
    default:
        *x = wide ? exp2(-20 + 40 * u) : 0.01 + 9.99 * u;
        *y = wide ? -60 + 120 * v : -10 + 20 * v;
    }
    if (f == F_EXPL || f == F_SINHL)
        *x += *x * 0x1p-60L * urand(); /* use the low 11 bits of the x87 significand too */
    if (wide && f == F_LOG && u < 0.3)
        *x = 1.0 + (v - 0.5) * 0x1p-6; /* near 1 */
}

int main(int argc, char **argv)
{
    long n = argc > 1 ? atol(argv[1]) : 200000;
    proto_init();
    q_init();
    printf("# function\trange\tmode\tsamples\tfallbacks\tmismatches\n");
    long total_bad = 0;
    for (int f = 0; f < NF; f++)
        for (int wide = 0; wide < 2; wide++)
            for (int mi = 0; mi < 4; mi++) {
                long bad = 0, fb = 0, cnt = (f >= F_EXPL) ? n / 4 : n;
                for (long i = 0; i < cnt; i++) {
                    long double x, y = 0;
                    draw(f, wide, &x, &y);
                    if (f >= F_EXPF && f <= F_POWF) { x = (float)x; y = (float)y; }
                    if (f < F_EXPF) { x = (double)x; y = (double)y; }
                    fesetround(FE_TONEAREST);
                    Q r = ref(f, (Q)x, (Q)y);
                    int em = effmode(mi, r < 0);
                    unsigned long fb0 = proto_fallbacks;
                    fesetround(MODES[mi]);
                    long double got;
                    switch (f) {
                    case F_EXP: got = proto_exp((double)x); break;
                    case F_LOG: got = proto_log((double)x); break;
                    case F_SIN: got = proto_sin((double)x); break;
                    case F_POW: got = proto_pow((double)x, (double)y); break;
                    case F_EXPF: got = proto_expf_t((float)x); break;
                    case F_LOGF: got = proto_logf_t((float)x); break;
                    case F_SINF: got = proto_sinf_t((float)x); break;
                    case F_POWF: got = proto_powf_t((float)x, (float)y); break;
                    case F_EXPL: got = proto_expl(x); break;
                    default: got = proto_sinhl(x); break;
                    }
                    fesetround(FE_TONEAREST);
                    if (proto_fallbacks != fb0) { fb++; continue; }
                    long double want = f < F_EXPF ? (long double)q_to_d(r, em)
                                     : f <= F_POWF ? (long double)q_to_f(r, em) : q_to_ld(r, em);
                    if (memcmp(&got, &want, 10) != 0) {
                        if (bad < 3)
                            printf("  MISMATCH %s %s x=%La y=%La got=%La want=%La\n", FN[f], MN[mi], x, y, got, want);
                        bad++;
                    }
                }
                printf("%s\t%s\t%s\t%ld\t%ld\t%ld\n", FN[f], wide ? "wide" : "bench", MN[mi], cnt, fb, bad);
                total_bad += bad;
            }
    printf("# total mismatches %ld\n", total_bad);
    return total_bad != 0;
}
