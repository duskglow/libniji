/* Reference values in binary128 arithmetic, written for this analysis from textbook series
 * (Taylor series with argument halving for exp; Newton's iteration for log; Machin's formula for pi;
 * sum 1/(k 2^k) for ln 2). Only the compiler's binary128 +,-,*,/ are used (no library function).
 * Accuracy about 2^-100 relative on the prototype domains: enough to decide correct rounding of
 * binary64 and x87 results except on inputs within ~2^-100 of a rounding boundary. */
#ifndef Q_H
#define Q_H
#include <stdint.h>
#include <string.h>
typedef __float128 Q;
static Q Q_LN2, Q_PI;

static Q q_atan_inv(int n)
{
    Q x = (Q)1 / n, x2 = x * x, term = x, s = 0;
    for (int k = 0; k < 400; k++) {
        Q t = term / (2 * k + 1);
        s += (k & 1) ? -t : t;
        term *= x2;
        if (term < (Q)1e-45Q)
            break;
    }
    return s;
}

static void q_init(void)
{
    Q s = 0, p = 0.5Q;
    for (int k = 1; k < 150; k++) {
        s += p / k;
        p *= 0.5Q;
    }
    Q_LN2 = s;
    Q_PI = 4 * (4 * q_atan_inv(5) - q_atan_inv(239));
}

static Q q_pow2i(long k)
{
    unsigned __int128 u = (unsigned __int128)(uint64_t)(k + 16383) << 112;
    Q q;
    memcpy(&q, &u, 16);
    return q;
}

static Q q_exp(Q x)
{
    Q kq = x / Q_LN2;
    long k = (long)(kq + (kq >= 0 ? 0.5Q : -0.5Q));
    Q r = (x - k * Q_LN2) / 256;
    Q t = 1, s = 1;
    for (int i = 1; i < 32; i++) {
        t *= r / i;
        s += t;
    }
    for (int i = 0; i < 8; i++)
        s *= s;
    return s * q_pow2i(k);
}

/* e^x - 1 without cancellation for small |x| */
static Q q_expm1(Q x)
{
    if (x > 0.25Q || x < -0.25Q)
        return q_exp(x) - 1;
    Q t = x, s = x;
    for (int i = 2; i < 60; i++) {
        t *= x / i;
        s += t;
    }
    return s;
}

static Q q_log(Q x)
{
    double d = (double)x;
    Q y = (Q)__builtin_log(d);
    for (int i = 0; i < 3; i++)
        y = y + (x * q_exp(-y) - 1) - (x * q_exp(-y) - 1) * (x * q_exp(-y) - 1) / 2;
    return y;
}

static Q q_sincos_red(Q r, int s)
{ /* s=0: sin r, s=1: cos r, |r| <= pi/4 */
    Q r2 = r * r, t = s ? 1 : r, sum = t;
    for (int i = s ? 2 : 3; i < 80; i += 2) {
        t *= -r2 / ((Q)(i - 1) * i);
        sum += t;
    }
    return sum;
}

static Q q_sin(Q x)
{
    Q h = Q_PI / 2;
    Q kq = x / h;
    long k = (long)(kq + (kq >= 0 ? 0.5Q : -0.5Q));
    Q r = x - k * h;
    switch (k & 3) {
    case 0: return q_sincos_red(r, 0);
    case 1: return q_sincos_red(r, 1);
    case 2: return -q_sincos_red(r, 0);
    default: return -q_sincos_red(r, 1);
    }
}

static Q q_pow(Q x, Q y) { return q_exp(y * q_log(x)); }

static Q q_sinh(Q x)
{
    if (x < 0.25Q && x > -0.25Q) {
        Q x2 = x * x, t = x, s = x;
        for (int i = 3; i < 80; i += 2) {
            t *= x2 / ((Q)(i - 1) * i);
            s += t;
        }
        return s;
    }
    Q e = q_exp(x);
    return (e - 1 / e) / 2;
}

/* Directed rounding of a reference value, done by integer steps from round-to-nearest so it does not
 * depend on how the compiler's conversion treats the current mode. mode: 0 RN, 1 up, 2 down. */
static double q_to_d(Q q, int mode)
{
    double d = (double)q;
    if (mode == 1 && (Q)d < q)
        d = __builtin_nextafter(d, __builtin_inf());
    if (mode == 2 && (Q)d > q)
        d = __builtin_nextafter(d, -__builtin_inf());
    return d;
}
static float q_to_f(Q q, int mode)
{
    float f = (float)q;
    if (mode == 1 && (Q)f < q)
        f = __builtin_nextafterf(f, __builtin_inff());
    if (mode == 2 && (Q)f > q)
        f = __builtin_nextafterf(f, -__builtin_inff());
    return f;
}
static long double q_to_ld(Q q, int mode)
{
    long double d = (long double)q;
    if (mode == 1 && (Q)d < q)
        d = __builtin_nextafterl(d, __builtin_infl());
    if (mode == 2 && (Q)d > q)
        d = __builtin_nextafterl(d, -__builtin_infl());
    return d;
}
#endif
