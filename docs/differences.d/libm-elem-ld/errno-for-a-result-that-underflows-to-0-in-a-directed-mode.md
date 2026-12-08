---
order: 50
---
case: `errno` for a result that underflows to ±0 in a directed mode (`atanl`, `log1pl` of the smallest subnormals)
libniji: `ERANGE` (§10.0: an underflow to zero).
glibc: Not set.
decision: D-10.14 (s10_0_f_0)
