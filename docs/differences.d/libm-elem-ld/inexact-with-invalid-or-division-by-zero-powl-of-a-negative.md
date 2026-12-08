---
order: 40
---
case: Inexact with invalid or division by zero (`powl` of a negative base to a non-integer power, `powl(±0, y<0)`, `log1pl(x<−1)`)
libniji: Not raised: the result is a NaN or an infinity, not a rounded value.
glibc: Raised as well.
decision: D-10.14 (s10_0_f_0)
