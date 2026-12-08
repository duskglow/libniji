---
order: 40
---
case: `errno` for a subnormal result, or a result rounded to the largest finite value, of `exp`, `exp2`, `exp10`, `pow` (and their `float` forms)
libniji: Not set (flags only), as for every function.
glibc: `ERANGE` for some such operands, not for others.
decision: D-10.14 (s10_0_f_0; three-way: spec kept)
