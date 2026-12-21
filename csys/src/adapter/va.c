/* Class adapter (proposed, OD-C1): va_arg accessors, one per C type class, each a single
 * `va_arg` of the next argument of a va_list Rust holds. Kept apart from variadic.c, whose
 * entry points name the products' exports: a test executable that reads a va_list (the
 * formatting engines) links these without the variadic entry points. */
#include <stdarg.h>
#include "niji_csys.h"

/* The next argument as a register-sized value. */
long niji_va_long(void *ap) { return va_arg(*(va_list *)ap, long); }

/* The formatted-I/O families' floating arguments: a double, and a long double stored at `out`
 * (16 bytes, 16-aligned) with its trailing x87 padding bytes zeroed. */
double niji_va_double(void *ap) { return va_arg(*(va_list *)ap, double); }
void niji_va_ldouble(void *ap, long double *out)
{
    long double v = va_arg(*(va_list *)ap, long double);
    const unsigned char *src = (const unsigned char *)&v;
    unsigned char *dst = (unsigned char *)out;
    dst[0] = src[0]; dst[1] = src[1]; dst[2] = src[2]; dst[3] = src[3];
    dst[4] = src[4]; dst[5] = src[5]; dst[6] = src[6]; dst[7] = src[7];
    dst[8] = src[8]; dst[9] = src[9];
    dst[10] = 0; dst[11] = 0; dst[12] = 0; dst[13] = 0; dst[14] = 0; dst[15] = 0;
}
