---
order: 760
---
area: `__snprintf_chk` and `__swprintf_chk` (and the `v` forms) with a bound larger than the object
libniji: Terminate only when output would land beyond the object (C0.5).
glibc: Terminate whenever the bound exceeds the object, even when the result fits.
decision: D-C0.5
clauses: `s0_6_c0_5_0`
