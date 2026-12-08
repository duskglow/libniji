---
order: 2310
---
area: `errno` after `syslog`
libniji: Unchanged, whatever became of the message.
glibc: Holds the failed send's error (`ECONNREFUSED`, `EMSGSIZE`, `EPIPE`).
decision: X3 (`errno` is written only for a reported failure) and §26.1 Guarantees ("it never reports failure"); POSIX is silent
clauses: `s26_1_g_4`, `s0_6_c0_1_2`
