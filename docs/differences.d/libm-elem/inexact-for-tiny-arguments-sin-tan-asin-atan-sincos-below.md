---
order: 20
---
case: Inexact for tiny arguments (`sin`, `tan`, `asin`, `atan`, `sincos` below about 2^-26; `cos`, `acos`, `cosh` of tiny ones; `atan2` limits)
libniji: Raised (the result is inexact).
glibc: Not raised.
decision: D-10.14 (C F.10: unspecified) (s10_0_f_0)
