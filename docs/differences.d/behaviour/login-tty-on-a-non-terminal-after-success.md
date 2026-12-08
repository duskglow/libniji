---
order: 1660
---
area: `login_tty` on a non-terminal; after success
libniji: Changes nothing; `errno` untouched.
glibc: Has already called `setsid`; leaves `EPERM` in `errno`.
decision: D-19.4
clauses: `s19_4_c_7`
