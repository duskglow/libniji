---
order: 30
---
case: Inexact for exact results (`cbrt(27)`, `log2(2^k)`, `log10(10^k)`, `exp10(k)`, `pow(3, 4)`, `pow(0.25, 0.5)`)
libniji: Not raised; no underflow for an exact subnormal result (`exp2(−1074)`, `pow(2, −1074)`).
glibc: Raised (with underflow for the subnormal ones).
decision: D-10.14 (s10_0_f_0)
