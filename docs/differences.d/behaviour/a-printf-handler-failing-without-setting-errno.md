---
order: 550
---
area: A printf handler failing without setting `errno`
libniji: The call fails with `EINVAL` (the spec requires an error number).
glibc: Fails with `errno` 0.
decision: D-12.8 (spec over reference)
clauses: `s12_11_c_1`, `s12_6_f_0`
