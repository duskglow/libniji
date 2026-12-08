---
order: 1850
---
area: A single-character collating element in a bracket (`[[.é.]]`) in a UTF-8 locale
libniji: Accepted (POSIX; §14.9); `fnmatch` and `glob` share the bracket machinery and agree.
glibc: `REG_ECOLLATE` (while its `fnmatch` accepts it).
decision: D-14.4
clauses: `s14_9_c_1_1`, `s14_9_f_0`, `s14_7_c_1`
