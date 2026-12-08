---
order: 2860
---
area: `modify_ldt` failing (an unknown function, a short descriptor, a bad address)
libniji: -1 with `errno` (`ENOSYS`, `EINVAL`, `EFAULT`), per modify_ldt(2): the kernel's 32-bit result is read as an `int`.
glibc: Returns the negated error number (-38, -22) with `errno` untouched (probed on 5.10 and 6.8).
decision: §24.6 and C0.1 (three-way: the spec's thin wrapper and modify_ldt(2)'s RETURN VALUE agree on -1 with `errno`); D-24.11
clauses: `s24_6_c_4`, `s0_6_c0_1_1`
