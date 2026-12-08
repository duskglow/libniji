---
order: 580
---
area: printf argument position over `NL_ARGMAX` (`%4097$d`, `*4097$`)
libniji: Fails with `EINVAL` (POSIX's range `[1, NL_ARGMAX]`).
glibc: Reads the argument.
decision: D-12.18
clauses: `s12_6_c_6`
