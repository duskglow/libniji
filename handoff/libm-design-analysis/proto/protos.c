/* Design-analysis prototypes (LIBM-DESIGN-ANALYSIS). Not product code. Written from:
 *  Tang, "Table-driven implementation of the exponential function", ACM TOMS 15(2) 1989;
 *  Tang, "Table-driven implementation of the logarithm function", ACM TOMS 16(4) 1990;
 *  Ziv, "Fast evaluation of elementary mathematical functions with correctly rounded last bit",
 *    ACM TOMS 17(3) 1991 (the rounding test);
 *  Boldo, Graillat, Muller, "On the robustness of the 2Sum and Fast2Sum algorithms", ACM TOMS 44(1) 2017
 *    (error-free transforms in directed rounding: the reason one bound can serve every mode);
 *  Muller et al., Handbook of Floating-Point Arithmetic, 2nd ed. 2018 (double-double, FMA products).
 * Every polynomial is a truncated Taylor series with exact rational coefficients; every table is computed
 * at start-up from the binary128 reference in q.h. Error bounds below are estimates for this analysis,
 * checked by measurement (check.c), not proofs.
 *
 * Mode-agnostic rounding test: given z = zh + zl with |z - f(x)| <= b, the result is
 * R(zh + (zl + b')) if it equals R(zh + (zl - b')), where R is the CALLER'S rounding (no MXCSR read) and
 * b' = b inflated so the inner sums cannot round inside [z - b, z + b]. R is monotone in every IEEE
 * mode, so equality of the two ends decides R(f(x)). The kernel runs in the caller's mode; its bound
 * includes the directed-mode error of the error-free transforms. */
#include <fenv.h>
#include <math.h>
#include <stdint.h>
#include <string.h>
#include "q.h"

#define FMA __builtin_fma
static inline uint64_t asu(double x) { uint64_t u; memcpy(&u, &x, 8); return u; }
static inline double asd(uint64_t u) { double x; memcpy(&x, &u, 8); return x; }
static inline uint32_t asuf(float x) { uint32_t u; memcpy(&u, &x, 4); return u; }

__thread unsigned long proto_fallbacks;
#define FALLBACK(expr) do { proto_fallbacks++; return (expr); } while (0)

/* ---------------- tables ---------------- */
static double ET_hi[128], ET_lo[128];          /* 2^(j/128) */
static double LG_c[257], LG_hi[257], LG_lo[257]; /* c_j (9 bits), -log(c_j): hi on 2^-43 grid, lo */
static double S6L, S120L;                         /* low parts of 1/6 and 1/120 */
static const double LN2_D = 0x1.62e42fefa39efp-1; /* ln 2 rounded to double */
static double SN_hi[128], SN_lo[128], CS_hi[128], CS_lo[128]; /* sin, cos (j pi/64) */
static double EF_T[32];                          /* float: 2^(j/32) */
static double LF_c[33], LF_T[33];                /* float log: 1/mid, -log c */
static double L2F_T[33];                         /* float pow: -log2 c */
static double SF_S[64], SF_C[64];                /* float sin: sin, cos(j pi/32) */
static double LN2N_1, LN2N_2, LN2N_3, INV_LN2N;  /* ln2/128 in three parts */
static double LN2_HI, LN2_LO, INV_LN2;
static double PI64_1, PI64_2, PI64_3, INV_PI64;
static double PI32_1, PI32_2, INV_PI32;

static double round_bits(double x, int bits)
{ /* round to `bits` significant bits */
    int e;
    frexp(x, &e);
    double s = ldexp(1.0, bits - e);
    return nearbyint(x * s) / s;
}

void proto_init(void)
{
    q_init();
    Q ln2n = Q_LN2 / 128;
    LN2N_1 = round_bits((double)ln2n, 36);
    LN2N_2 = (double)(ln2n - LN2N_1);
    LN2N_3 = (double)(ln2n - LN2N_1 - LN2N_2);
    INV_LN2N = (double)(128 / Q_LN2);
    LN2_HI = nearbyint((double)Q_LN2 * 0x1p43) * 0x1p-43;
    LN2_LO = (double)(Q_LN2 - LN2_HI);
    INV_LN2 = (double)(1 / Q_LN2);
    for (int j = 0; j < 128; j++) {
        Q t = q_exp(Q_LN2 * j / 128);
        ET_hi[j] = (double)t;
        ET_lo[j] = (double)(t - ET_hi[j]);
    }
    S6L = (double)((Q)1 / 6 - (Q)(1.0 / 6));
    S120L = (double)((Q)1 / 120 - (Q)(1.0 / 120));
    for (int j = 0; j <= 256; j++) {
        double c = j == 0 ? 1.0 : j == 256 ? 0.5 : round_bits(1.0 / (1.0 + j / 256.0), 9);
        LG_c[j] = c;
        Q t = -q_log((Q)c);
        LG_hi[j] = nearbyint((double)t * 0x1p43) * 0x1p-43;
        LG_lo[j] = (double)(t - LG_hi[j]);
    }
    Q pi64 = Q_PI / 64;
    PI64_1 = round_bits((double)pi64, 38);
    PI64_2 = (double)(pi64 - PI64_1);
    PI64_3 = (double)(pi64 - PI64_1 - PI64_2);
    INV_PI64 = (double)(64 / Q_PI);
    for (int j = 0; j < 128; j++) {
        Q a = Q_PI * j / 64;
        Q s = q_sin(a), c = q_sin(a + Q_PI / 2);
        SN_hi[j] = (double)s; SN_lo[j] = (double)(s - SN_hi[j]);
        CS_hi[j] = (double)c; CS_lo[j] = (double)(c - CS_hi[j]);
    }
    for (int j = 0; j < 32; j++)
        EF_T[j] = (double)q_exp(Q_LN2 * j / 32);
    for (int j = 0; j <= 32; j++) {
        double c = j == 0 ? 1.0 : j == 32 ? 0.5 : 1.0 / (1.0 + j / 32.0);
        LF_c[j] = c;
        Q l = -q_log((Q)c);
        LF_T[j] = (double)l;
        L2F_T[j] = (double)(l / Q_LN2);
    }
    Q pi32 = Q_PI / 32;
    PI32_1 = (double)pi32;
    PI32_2 = (double)(pi32 - PI32_1);
    INV_PI32 = (double)(32 / Q_PI);
    for (int j = 0; j < 64; j++) {
        Q a = Q_PI * j / 32;
        SF_S[j] = (double)q_sin(a);
        SF_C[j] = (double)q_sin(a + Q_PI / 2);
    }
}

/* ---------------- shared primitives ---------------- */
static const double SHIFT = 0x1.8p52;
#define TWOSUM(a, b, s, e) do { double _a = (a), _b = (b); s = _a + _b; double _bb = s - _a; \
        e = (_a - (s - _bb)) + (_b - _bb); } while (0)
#define FAST2SUM(a, b, s, e) do { double _a = (a), _b = (b); s = _a + _b; e = (_a - s) + _b; } while (0)

/* mode-agnostic test: returns 1 and sets *out when R(zh+zl+-b) agree */
static inline int ziv(double zh, double zl, double b, double *out)
{
    double up = zh + (zl + b), dn = zh + (zl - b);
    *out = up;
    return up == dn;
}

/* exp core on a double-double argument (rh + rl after reduction is done inside):
 * returns T_j * e^r as (zh, zl) and the power of two m. Relative bound ~2^-66 (estimate). */
static inline void exp_core(double xh, double xl, double *zh, double *zl, int64_t *m)
{
    double kd = __builtin_roundeven(xh * INV_LN2N); /* roundsd imm: nearest in every caller mode */
    int64_t k = (int64_t)kd;
    double t = FMA(-kd, LN2N_1, xh);            /* exact: kd*L1 exact, Sterbenz */
    double qh = kd * LN2N_2, ql = FMA(kd, LN2N_2, -qh);
    double rh, e1;
    TWOSUM(t, -qh, rh, e1);
    double rl = e1 - ql - kd * LN2N_3 + xl;
    int j = (int)(k & 127);
    *m = k >> 7;
    double Th = ET_hi[j], Tl = ET_lo[j];
    double r2 = rh * rh;
    double p = r2 * (0.5 + rh * (1.0 / 6 + rh * (1.0 / 24 + rh * (1.0 / 120 + rh * (1.0 / 720)))));
    double ph = Th * rh, pl = FMA(Th, rh, -ph);
    double lo = pl + Th * (rl + p + rh * rl) + Tl * (1 + rh);
    double s, e;
    FAST2SUM(Th, ph, s, e);
    *zh = s;
    *zl = e + lo;
}

/* ---------------- double ---------------- */
double proto_exp(double x)
{
    uint64_t top = (asu(x) >> 52) & 0x7ff;
    if (top - 0x3c9 >= 0x408 - 0x3c9) /* |x| < 2^-54 or |x| >= 512 or nan/inf */
        FALLBACK(exp(x));
    double zh, zl;
    int64_t m;
    exp_core(x, 0, &zh, &zl, &m);
    double sc = asd((uint64_t)(1023 + m) << 52);
    zh *= sc; zl *= sc;
    double r;
    if (ziv(zh, zl, zh * 0x1p-65, &r))
        return r;
    FALLBACK(exp(x));
}

/* log core: (hi, lo) of log x for x positive normal, |error| <= 2^-68 |log x| + 2^-53 r^2 (estimate).
 * want_rr: also return r (for the bound). */
static inline void log_core(double x, double *zh, double *zl, double *rr, int exact_sq)
{
    uint64_t u = asu(x);
    int64_t e = (int64_t)(u >> 52) - 1023;
    double mm = asd((u & 0x000fffffffffffffULL) | 0x3ff0000000000000ULL);
    int j = (int)(((u & 0x000fffffffffffffULL) + (1ULL << 43)) >> 44); /* round(256 (m-1)), 0..256 */
    double r = FMA(mm, LG_c[j], -1.0);                                    /* exact */
    double t1 = (double)e * LN2_HI + LG_hi[j];                            /* exact */
    double tl = (double)e * LN2_LO + LG_lo[j];
    double r2 = r * r;
    double h, l;
    TWOSUM(t1, r, h, l);
    if (exact_sq) {
        double hr = 0.5 * r, sh = hr * r, sl = FMA(hr, r, -sh);
        double p3 = r2 * r * (1.0 / 3 + r * (-1.0 / 4 + r * (1.0 / 5 + r * (-1.0 / 6 + r * (1.0 / 7 + r * (-1.0 / 8 + r * (1.0 / 9)))))));
        double h2, l2;
        TWOSUM(h, -sh, h2, l2);
        double lo = l + l2 - sl + p3 + tl;
        FAST2SUM(h2, lo, *zh, *zl);
    } else {
        double p = r2 * (-0.5 + r * (1.0 / 3 + r * (-1.0 / 4 + r * (1.0 / 5 + r * (-1.0 / 6 + r * (1.0 / 7 + r * (-1.0 / 8)))))));
        double lo = l + p + tl;
        FAST2SUM(h, lo, *zh, *zl);
    }
    *rr = r2;
}

double proto_log(double x)
{
    uint64_t u = asu(x);
    if (u - 0x0010000000000000ULL >= 0x7ff0000000000000ULL - 0x0010000000000000ULL)
        FALLBACK(log(x)); /* <= 0, subnormal, inf, nan */
    if (x == 1.0)
        return 0.0;
    double zh, zl, r2;
    log_core(x, &zh, &zl, &r2, 0);
    double b = FMA(fabs(zh), 0x1p-66, r2 * 0x1p-52);
    double r;
    if (ziv(zh, zl, b, &r))
        return r;
    FALLBACK(log(x));
}

double proto_sin(double x)
{
    uint64_t top = (asu(x) >> 52) & 0x7ff;
    if (top - 0x3e5 >= 0x409 - 0x3e5) /* |x| < 2^-26 or |x| >= 1024 or nan/inf */
        FALLBACK(sin(x));
    double kd = __builtin_roundeven(x * INV_PI64);
    int64_t k = (int64_t)kd;
    double t = FMA(-kd, PI64_1, x); /* exact */
    double qh = kd * PI64_2, ql = FMA(kd, PI64_2, -qh);
    double rh, e1;
    TWOSUM(t, -qh, rh, e1);
    double rl = e1 - ql - kd * PI64_3;
    int j = (int)(k & 127);
    double Sh = SN_hi[j], Sl = SN_lo[j], Ch = CS_hi[j], Cl = CS_lo[j];
    double r2 = rh * rh;
    double cm1 = r2 * (-0.5 + r2 * (1.0 / 24 + r2 * (-1.0 / 720 + r2 * (1.0 / 40320))));
    double smr = rh * r2 * (-1.0 / 6 + r2 * (1.0 / 120 + r2 * (-1.0 / 5040 + r2 * (1.0 / 362880))));
    double ch = Ch * rh, cl = FMA(Ch, rh, -ch);
    double zh, e;
    TWOSUM(Sh, ch, zh, e);
    double zl = e + cl + (Sl + Ch * rl + Cl * rh) + FMA(Sh, cm1, Ch * smr);
    FAST2SUM(zh, zl, zh, zl); /* zl holds ~2^-12 zh: normalise so the test's inner sums stay exact enough */
    double r;
    if (ziv(zh, zl, fabs(zh) * 0x1p-61, &r)) /* two directed-mode roundings of ~2^-12 zh terms: ~2^-62.5 */
        return r;
    FALLBACK(sin(x));
}

double proto_pow(double x, double y)
{
    uint64_t ux = asu(x), uy = asu(y);
    if (ux - 0x0010000000000000ULL >= 0x7ff0000000000000ULL - 0x0010000000000000ULL
        || ((uy >> 52) & 0x7ff) - 0x3c9 >= 0x7ff - 0x3c9)
        FALLBACK(pow(x, y)); /* x <= 0, subnormal, special; |y| tiny or y inf/nan */
    if (x == 1.0)
        return 1.0;
    double Lh, Ll, r2;
    log_core(x, &Lh, &Ll, &r2, 1);
    double yh = y * Lh, yl = FMA(y, Lh, -yh) + y * Ll;
    if (fabs(yh) > 700.0 || fabs(yh) < 0x1p-54)
        FALLBACK(pow(x, y));
    double zh, zl;
    int64_t m;
    exp_core(yh, yl, &zh, &zl, &m);
    double sc = asd((uint64_t)(1023 + m) << 52);
    zh *= sc; zl *= sc;
    double r;
    if (ziv(zh, zl, zh * FMA(fabs(yh), 0x1p-66, 0x1p-63), &r)) /* log error grows with |y log x| */
        return r;
    FALLBACK(pow(x, y));
}

/* ---------------- float: one evaluation in double ----------------
 * _t: with a mode-agnostic rounding test (design B/D); _n: no test, the bare kernel (design A, whose
 * exceptions an exhaustive sweep must list). */
static inline double expf_k(double x)
{
    double kd = __builtin_roundeven(x * (32 * 1.4426950408889634));
    int64_t k = (int64_t)kd;
    double r = FMA(-kd, 0.6931471805599453 / 32, x);
    r = FMA(-kd, 2.3190468138462996e-17 / 32, r);
    double p = 1 + r * (1 + r * (0.5 + r * (1.0 / 6 + r * (1.0 / 24 + r * (1.0 / 120)))));
    double T = asd(asu(EF_T[k & 31]) + ((uint64_t)(k >> 5) << 52));
    return T * p;
}
static inline int zivf(double y, double b, float *out)
{
    float up = (float)(y + b), dn = (float)(y - b);
    *out = up;
    return up == dn;
}
float proto_expf_t(float xf)
{
    uint32_t a = asuf(xf) & 0x7fffffff;
    if (a - 0x32800000u >= 0x42ae0000u - 0x32800000u) /* |x| < 2^-26 or |x| >= 87 */
        FALLBACK(expf(xf));
    double y = expf_k(xf);
    float r;
    if (zivf(y, y * 0x1p-45, &r))
        return r;
    FALLBACK(expf(xf));
}
float proto_expf_n(float xf)
{
    uint32_t a = asuf(xf) & 0x7fffffff;
    if (a - 0x32800000u >= 0x42ae0000u - 0x32800000u)
        FALLBACK(expf(xf));
    return (float)expf_k(xf);
}

static inline double logf_k(float xf, double *rr)
{
    uint32_t u = asuf(xf);
    int e = (int)(u >> 23) - 127;
    uint32_t mant = u & 0x7fffff;
    int j = (int)((mant + (1u << 17)) >> 18); /* round(32 (m-1)) */
    double m = 1.0 + mant * 0x1p-23;
    double r = FMA(m, LF_c[j], -1.0);
    double p = r * (1 + r * (-0.5 + r * (1.0 / 3 + r * (-1.0 / 4 + r * (1.0 / 5 + r * (-1.0 / 6 + r * (1.0 / 7)))))));
    *rr = r;
    return (e * LN2_D + LF_T[j]) + p; /* LF_T[32] == LN2_D: exact cancellation below 1 */
}
float proto_logf_t(float xf)
{
    uint32_t u = asuf(xf);
    if (u - 0x00800000u >= 0x7f800000u - 0x00800000u)
        FALLBACK(logf(xf));
    if (u == 0x3f800000u)
        return 0.0f;
    double r;
    double y = logf_k(xf, &r);
    float out;
    if (zivf(y, fabs(y) * 0x1p-46, &out))
        return out;
    FALLBACK(logf(xf));
}
float proto_logf_n(float xf)
{
    uint32_t u = asuf(xf);
    if (u - 0x00800000u >= 0x7f800000u - 0x00800000u)
        FALLBACK(logf(xf));
    if (u == 0x3f800000u)
        return 0.0f;
    double r;
    return (float)logf_k(xf, &r);
}

static inline double sinf_k(float xf)
{
    double x = xf;
    double kd = __builtin_roundeven(x * INV_PI32);
    int64_t k = (int64_t)kd;
    double r = FMA(-kd, PI32_1, x);
    r = FMA(-kd, PI32_2, r);
    int j = (int)(k & 63);
    double r2 = r * r;
    double cm1 = r2 * (-0.5 + r2 * (1.0 / 24 + r2 * (-1.0 / 720)));
    double sr = r + r * r2 * (-1.0 / 6 + r2 * (1.0 / 120 + r2 * (-1.0 / 5040)));
    return FMA(SF_C[j], sr, SF_S[j] * cm1) + SF_S[j];
}
float proto_sinf_t(float xf)
{
    uint32_t a = asuf(xf) & 0x7fffffff;
    if (a - 0x39800000u >= 0x49800000u - 0x39800000u) /* |x| < 2^-12 or |x| >= 2^20 */
        FALLBACK(sinf(xf));
    double y = sinf_k(xf);
    float r;
    if (zivf(y, fabs(y) * 0x1p-44, &r))
        return r;
    FALLBACK(sinf(xf));
}
float proto_sinf_n(float xf)
{
    uint32_t a = asuf(xf) & 0x7fffffff;
    if (a - 0x39800000u >= 0x49800000u - 0x39800000u)
        FALLBACK(sinf(xf));
    return (float)sinf_k(xf);
}

float proto_powf_t(float xf, float yf)
{
    uint32_t u = asuf(xf), uy = asuf(yf) & 0x7fffffff;
    if (u - 0x00800000u >= 0x7f800000u - 0x00800000u || uy - 0x32800000u >= 0x7f800000u - 0x32800000u)
        FALLBACK(powf(xf, yf));
    if (u == 0x3f800000u)
        return 1.0f;
    int e = (int)(u >> 23) - 127;
    uint32_t mant = u & 0x7fffff;
    int j = (int)((mant + (1u << 17)) >> 18);
    double m = 1.0 + mant * 0x1p-23;
    double r = FMA(m, LF_c[j], -1.0);
    const double il = 1.4426950408889634;
    double p = r * (il + r * (-il / 2 + r * (il / 3 + r * (-il / 4 + r * (il / 5 + r * (-il / 6 + r * (il / 7)))))));
    double l2 = (double)e + L2F_T[j] + p;
    double t = (double)yf * l2;
    if (!(fabs(t) < 125.0))
        FALLBACK(powf(xf, yf));
    double kd = __builtin_roundeven(t * 32.0);
    int64_t k = (int64_t)kd;
    double s = FMA(kd, -1.0 / 32, t) * 0.6931471805599453;
    double q = 1 + s * (1 + s * (0.5 + s * (1.0 / 6 + s * (1.0 / 24 + s * (1.0 / 120)))));
    double T = asd(asu(EF_T[k & 31]) + ((uint64_t)(k >> 5) << 52));
    double y = T * q;
    float out;
    if (zivf(y, y * 0x1p-42, &out))
        return out;
    FALLBACK(powf(xf, yf));
}

/* ---------------- long double through the shared double-double core ----------------
 * expl and sinhl use exp_core_dd: T_j e^r in double-double with a degree-8 Taylor series whose
 * first three steps run in double-double (relative bound ~2^-90, estimate), then one x87 addition
 * rounds to 64 bits in the caller's x87 mode, decided by the same mode-agnostic test. */
static inline void dd_mul(double ah, double al, double bh, double bl, double *ch, double *cl)
{
    double p = ah * bh, e = FMA(ah, bh, -p);
    e += ah * bl + al * bh;
    FAST2SUM(p, e, *ch, *cl);
}
static inline void exp_core_dd(double xh, double xl, double *zh, double *zl, int64_t *m)
{
    double kd = __builtin_roundeven(xh * INV_LN2N); /* roundsd imm: nearest in every caller mode */
    int64_t k = (int64_t)kd;
    double t = FMA(-kd, LN2N_1, xh);
    double qh = kd * LN2N_2, ql = FMA(kd, LN2N_2, -qh);
    double rh, e1, rl;
    TWOSUM(t, -qh, rh, e1);
    rl = e1 - ql - kd * LN2N_3 + xl;
    FAST2SUM(rh, rl, rh, rl);
    *m = k >> 7;
    /* tail q = 1/24 + r/120 + ... + r^4/40320 in double */
    double q = 1.0 / 24 + rh * (1.0 / 120 + rh * (1.0 / 720 + rh * (1.0 / 5040 + rh * (1.0 / 40320))));
    /* P3 = 1/6 + r q, P2 = 1/2 + r P3, P1 = 1 + r P2 (all dd); e^r - 1 = r P1; z = T + T (r P1) */
    double ph, pl, sh, sl, e;
    ph = rh * q; pl = FMA(rh, q, -ph) + rl * q;
    TWOSUM(1.0 / 6, ph, sh, e); sl = e + pl + S6L;
    dd_mul(rh, rl, sh, sl, &ph, &pl);
    TWOSUM(0.5, ph, sh, e); sl = e + pl;
    dd_mul(rh, rl, sh, sl, &ph, &pl);
    TWOSUM(1.0, ph, sh, e); sl = e + pl;
    dd_mul(rh, rl, sh, sl, &ph, &pl);
    int j = (int)(k & 127);
    double Th = ET_hi[j], Tl = ET_lo[j];
    double th, tl2;
    dd_mul(Th, Tl, ph, pl, &th, &tl2);
    TWOSUM(Th, th, *zh, e);
    *zl = e + tl2 + Tl;
}

static inline int ziv_ld(double zh, double zl, double b, long double *out)
{
    long double up = (long double)zh + (long double)(zl + b);
    long double dn = (long double)zh + (long double)(zl - b);
    *out = up;
    return up == dn;
}

long double proto_expl(long double x)
{
    double xh = (double)x;
    double ax = fabs(xh);
    if (!(ax >= 0x1p-30 && ax < 680.0))
        FALLBACK(expl(x));
    double xl = (double)(x - (long double)xh);
    double zh, zl;
    int64_t m;
    exp_core_dd(xh, xl, &zh, &zl, &m);
    double sc = asd((uint64_t)(1023 + m) << 52);
    zh *= sc; zl *= sc;
    long double r;
    if (ziv_ld(zh, zl, zh * 0x1p-86, &r))
        return r;
    FALLBACK(expl(x));
}

long double proto_sinhl(long double x)
{
    double xh = (double)x;
    double ax = fabs(xh);
    if (!(ax >= 0x1p-30 && ax < 700.0))
        FALLBACK(sinhl(x));
    double xl = (double)(x - (long double)xh);
    if (xh < 0) { xh = -xh; xl = -xl; }
    double dh, dl;
    if (ax < 0.125) {
        /* odd series x + x^3/3! + ... + x^17/17!; the x^3 and x^5 steps in double-double */
        double x2 = xh * xh, x2l = FMA(xh, xh, -x2) + 2 * xh * xl;
        double q = 1.0 / 5040 + x2 * (1.0 / 362880 + x2 * (1.0 / 39916800 + x2 * (1.0 / 6227020800.0
                   + x2 * (1.0 / 1307674368000.0 + x2 * (1.0 / 355687428096000.0)))));
        double ph, pl, sh, sl, e;
        ph = x2 * q; pl = FMA(x2, q, -ph);
        TWOSUM(1.0 / 120, ph, sh, e); sl = e + pl + S120L;
        dd_mul(x2, x2l, sh, sl, &ph, &pl);
        TWOSUM(1.0 / 6, ph, sh, e); sl = e + pl + S6L;
        dd_mul(x2, x2l, sh, sl, &ph, &pl);
        dd_mul(xh, xl, ph, pl, &ph, &pl);
        TWOSUM(xh, ph, dh, e); dl = e + pl + xl;
    } else {
        double Eh, El;
        int64_t m;
        exp_core_dd(xh, xl, &Eh, &El, &m);
        double sc = asd((uint64_t)(1023 + m - 1) << 52); /* E/2 */
        Eh *= sc; El *= sc;
        if (ax < 40.0) {
            /* 1/(2E) = (1/4)/(E/2) by one Newton step on the double-double */
            double ih = 0.25 / Eh;
            double il = (FMA(-Eh, ih, 0.25) - El * ih) / Eh;
            double e;
            TWOSUM(Eh, -ih, dh, e);
            dl = e + (El - il);
        } else {
            dh = Eh; dl = El;
        }
        FAST2SUM(dh, dl, dh, dl);
    }
    if (x < 0) { dh = -dh; dl = -dl; } /* sign before rounding: directed modes are not symmetric */
    long double r;
    if (ziv_ld(dh, dl, fabs(dh) * 0x1p-80, &r))
        return r;
    FALLBACK(sinhl(x));
}
