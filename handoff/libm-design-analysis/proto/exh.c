/* Exhaustive binary32 sweep (all 2^32 inputs) of the float prototypes in one rounding mode.
 * Reference: the stock x87 function (expl/logl/sinl, black box) rounded to float by integer steps;
 * where that value is within 2^-58 (relative) of a float rounding boundary, and on every mismatch,
 * the binary128 reference of q.h decides. Reports per function: fast-path results of the tested
 * variant (_t) that are wrong, its fallbacks, and the inputs where the bare kernel (_n, design A:
 * no runtime test) differs from the correctly rounded result: the exception list design A needs. */
#define _GNU_SOURCE
#include <fenv.h>
#include <math.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "q.h"

void proto_init(void);
extern __thread unsigned long proto_fallbacks;
float proto_expf_t(float), proto_expf_n(float), proto_logf_t(float), proto_logf_n(float);
float proto_sinf_t(float), proto_sinf_n(float);

static int FUNC, MODE, MI;
#define NT 32
static long bad_t[NT], fb_t[NT], exc_n[NT], qcalls[NT];

static float ld_to_f(long double v, int em)
{
    float f = (float)v; /* x87 in round-to-nearest here */
    if (em == 1 && (long double)f < v) f = nextafterf(f, INFINITY);
    if (em == 2 && (long double)f > v) f = nextafterf(f, -INFINITY);
    return f;
}
static int effm(long double v) { if (MI == 3) return v < 0 ? 1 : 2; return MI == 0 ? 0 : MI == 1 ? 1 : 2; }

static float reference(float x, int *usedq, int tid)
{
    long double v = FUNC == 0 ? expl(x) : FUNC == 1 ? logl(x) : sinl(x);
    int em = effm(v);
    float a = ld_to_f(v * (1 - 0x1p-58L), em), b = ld_to_f(v * (1 + 0x1p-58L), em);
    if (a == b && *usedq == 0)
        return a;
    qcalls[tid]++;
    *usedq = 1;
    Q r = FUNC == 0 ? q_exp((Q)x) : FUNC == 1 ? q_log((Q)x) : q_sin((Q)x);
    return q_to_f(r, effm((long double)r));
}

static void *work(void *arg)
{
    int tid = (int)(long)arg;
    unsigned long long lo = (1ULL << 32) / NT * tid, hi = (1ULL << 32) / NT * (tid + 1);
    float (*ft)(float) = FUNC == 0 ? proto_expf_t : FUNC == 1 ? proto_logf_t : proto_sinf_t;
    float (*fn)(float) = FUNC == 0 ? proto_expf_n : FUNC == 1 ? proto_logf_n : proto_sinf_n;
    enum { B = 4096 };
    static __thread float xs[B], gt[B], gn[B];
    static __thread unsigned char fbk[B], fbn[B];
    for (unsigned long long base = lo; base < hi; base += B) {
        int nb = (int)(hi - base < B ? hi - base : B);
        fesetround(MODE);
        for (int i = 0; i < nb; i++) {
            unsigned int u = (unsigned int)(base + i);
            float x;
            memcpy(&x, &u, 4);
            xs[i] = x;
            unsigned long f0 = proto_fallbacks;
            gt[i] = ft(x);
            fbk[i] = proto_fallbacks != f0;
            f0 = proto_fallbacks;
            gn[i] = fn(x);
            fbn[i] = proto_fallbacks != f0;
        }
        fesetround(FE_TONEAREST);
        for (int i = 0; i < nb; i++) {
            if (fbk[i]) fb_t[tid]++;
            if (fbk[i] && fbn[i]) continue;
            int usedq = 0;
            float w = reference(xs[i], &usedq, tid);
            int dt = !fbk[i] && memcmp(&gt[i], &w, 4) != 0, dn = !fbn[i] && memcmp(&gn[i], &w, 4) != 0;
            if (dt || dn) {
                if (!usedq) { usedq = 1; w = reference(xs[i], &usedq, tid); }
                if (!fbk[i] && memcmp(&gt[i], &w, 4) != 0) {
                    if (bad_t[tid] < 2) printf("  BAD_T x=%a got=%a want=%a\n", xs[i], gt[i], w);
                    bad_t[tid]++;
                }
                if (!fbn[i] && memcmp(&gn[i], &w, 4) != 0) exc_n[tid]++;
            }
        }
    }
    return NULL;
}

int main(int argc, char **argv)
{
    if (argc < 3) { fprintf(stderr, "usage: exh expf|logf|sinf RN|RU|RD|RZ\n"); return 2; }
    FUNC = !strcmp(argv[1], "expf") ? 0 : !strcmp(argv[1], "logf") ? 1 : 2;
    MI = !strcmp(argv[2], "RN") ? 0 : !strcmp(argv[2], "RU") ? 1 : !strcmp(argv[2], "RD") ? 2 : 3;
    MODE = MI == 0 ? FE_TONEAREST : MI == 1 ? FE_UPWARD : MI == 2 ? FE_DOWNWARD : FE_TOWARDZERO;
    proto_init();
    q_init();
    pthread_t th[NT];
    for (long t = 0; t < NT; t++) pthread_create(&th[t], NULL, work, (void *)t);
    long b = 0, fb = 0, ex = 0, qc = 0;
    for (int t = 0; t < NT; t++) { pthread_join(th[t], NULL); b += bad_t[t]; fb += fb_t[t]; ex += exc_n[t]; qc += qcalls[t]; }
    printf("EXH\t%s\t%s\twrong_t=%ld\tfallback_t=%ld\texceptions_n=%ld\tq_decided=%ld\n", argv[1], argv[2], b, fb, ex, qc);
    return b != 0;
}
