---
order: 30
---
case: Inexact for exact results (`powl` of exact powers, `cbrtl` of cubes, `log2l(2^k)`, `log10l(10^k)`, `exp10l(k)`, `exp2l(k)`)
libniji: Not raised (and no underflow for an exact subnormal result).
glibc: Raised, with underflow for the subnormal ones.
decision: D-10.14 (s10_0_f_0)
