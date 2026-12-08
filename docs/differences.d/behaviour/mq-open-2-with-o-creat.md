---
order: 2410
---
area: `__mq_open_2` with `O_CREAT`
libniji: Fails with `EINVAL` and creates nothing.
glibc: Fails the fortify check.
decision: D-25.3 (an error where one is possible)
clauses: `s0_6_c0_5_0`, `s25_3_f_0`
