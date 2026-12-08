---
order: 290
---
area: `errno` after a successful `tempnam`/`tmpnam`
libniji: Unchanged.
glibc: May hold `ENOENT` or `ENAMETOOLONG` from directory candidates it rejected.
decision: D-12.15
clauses: `s12_12_c_2`, `s0_6_c0_1_2`
