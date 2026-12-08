---
order: 1590
---
area: `tcflush`/`tcflow` with a bad argument on a non-terminal
libniji: `EINVAL` (the argument is checked first, as `tcsetattr`'s action).
glibc: `ENOTTY`.
decision: D-19.4
clauses: `s19_1_c_4`, `s19_1_f_0`
