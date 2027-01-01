/* Class adapter, floating ABI: by-value compat entries of totalorder* / totalordermag* for
 * `long double` (`_Float64x`) and `_Float128` (spec §10, D-10.2). Rust cannot name those C types
 * by value, so each entry takes the caller's values and forwards their addresses to the default
 * pointer-taking function (`totalorderl`, `totalorderf128`, ...). Linked into the libm product
 * only (`NIJI_LIBM`); local in `libm.a`, bound by `.symver` stubs in `libm.so.6`. */
#include "niji_csys.h"

int totalorderl(const long double *, const long double *);
int totalorderf64x(const long double *, const long double *);
int totalorderf128(const __float128 *, const __float128 *);
int totalordermagl(const long double *, const long double *);
int totalordermagf64x(const long double *, const long double *);
int totalordermagf128(const __float128 *, const __float128 *);

int niji_compat_totalorderl(long double x, long double y) { return totalorderl(&x, &y); }
int niji_compat_totalorderf64x(long double x, long double y) { return totalorderf64x(&x, &y); }
int niji_compat_totalorderf128(__float128 x, __float128 y) { return totalorderf128(&x, &y); }
int niji_compat_totalordermagl(long double x, long double y) { return totalordermagl(&x, &y); }
int niji_compat_totalordermagf64x(long double x, long double y) { return totalordermagf64x(&x, &y); }
int niji_compat_totalordermagf128(__float128 x, __float128 y) { return totalordermagf128(&x, &y); }
