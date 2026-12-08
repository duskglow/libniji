---
order: 520
---
area: `fwscanf` on a byte-oriented stream
libniji: Fails with `EINVAL` (D-12.14).
glibc: Returns `EOF` with `errno` unchanged.
decision: D-12.13, D-12.14
clauses: `s12_7_c_3`, `s12_1_c_4`, `s12_8_c_6`
