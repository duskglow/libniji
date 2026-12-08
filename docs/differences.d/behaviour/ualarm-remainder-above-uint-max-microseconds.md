---
order: 830
---
area: `ualarm` remainder above `UINT_MAX` microseconds
libniji: Saturates at `UINT_MAX - 1`.
glibc: Wraps modulo 2^32.
decision: D-23.2
clauses: `s23_4_c_1`
