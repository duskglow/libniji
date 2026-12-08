---
order: 50
---
case: `errno` for a result that underflows to ±0 in a directed mode (`sin`, `atan`, `atan2(x, 1)`, `tanh`, `asinh`, `log1p`, `expm1` and their `float` forms, of the smallest subnormals)
libniji: `ERANGE` (§10.0: an underflow to zero), with underflow raised.
glibc: Not set; for most of these operands the result is the smallest subnormal rather than ±0 (the first row); `tanh` and `tanhf` toward zero return −0 with underflow and no `ERANGE`. `atan2(x, 2)` of the smallest subnormal to nearest: `ERANGE` on both.
decision: D-10.14 (s10_0_f_0; probed 2026-11-05)
