---
order: 40
---
case: `errno` of a part that overflows to ±∞ or underflows to ±0, of a pole (`clog(0)`), of invalid raised by non-NaN operands (`cexp(0 + i∞)`)
libniji: `ERANGE`, `ERANGE`, `EDOM` (§10.0's rule, as for the real functions).
glibc: Not set, except incidentally (`ERANGE` for some underflows of `cexp` and `cpow`, the poles of `catan` and `catanh`).
decision: D-10.18 (three-way: C 7.3.2 lets an implementation set `errno`; the spec's rule kept) (s10_0_f_0)
