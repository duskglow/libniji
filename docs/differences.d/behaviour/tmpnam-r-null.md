---
order: 280
---
area: `tmpnam_r(NULL)`
libniji: Returns NULL with `errno` `EINVAL` (a NULL where the contract has an error channel).
glibc: Returns NULL and leaves `errno` alone.
decision: D-12.15
clauses: `s12_12_c_2`, `s0_6_c0_1_1`
