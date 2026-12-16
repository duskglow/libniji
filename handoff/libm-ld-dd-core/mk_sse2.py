"""Make the SSE2-baseline variant of the prototype: no FMA (Dekker/Veltkamp product), the shift
trick for k instead of roundsd, and the round-to-nearest check (one stmxcsr) in the long double
heads, so directed modes go to the fallback as design (d) item 6 says."""
import sys

src, dst = sys.argv[1], sys.argv[2]
t = open(src).read()

emul = r'''static inline double fma_emul(double a, double b, double c)
{
    const double sp = 134217729.0; /* 2^27 + 1 */
    double p = a * b;
    double ta = sp * a, ah = ta - (ta - a), al = a - ah;
    double tb = sp * b, bh = tb - (tb - b), bl = b - bh;
    double e = ((ah * bh - p) + ah * bl + al * bh) + al * bl;
    return (p + c) + e;
}
#define FMA fma_emul'''


def sub(old, new, count=1):
    global t
    n = t.count(old)
    if n != count:
        sys.exit(f"expected {count} of {old!r}, found {n}")
    t = t.replace(old, new)


sub('#define FMA __builtin_fma', '#include <xmmintrin.h>\n' + emul)
sub('double kd = __builtin_roundeven(xh * INV_LN2N); /* roundsd imm: nearest in every caller mode */',
    'double kd = (xh * INV_LN2N + 0x1.8p52) - 0x1.8p52; /* shift trick: caller mode, RN checked by the head */', 2)
sub('''long double proto_expl(long double x)
{''', '''long double proto_expl(long double x)
{
    if (_mm_getcsr() & 0x6000)
        FALLBACK(expl(x));''')
sub('''long double proto_sinhl(long double x)
{''', '''long double proto_sinhl(long double x)
{
    if (_mm_getcsr() & 0x6000)
        FALLBACK(sinhl(x));''')
open(dst, 'w').write(t)
