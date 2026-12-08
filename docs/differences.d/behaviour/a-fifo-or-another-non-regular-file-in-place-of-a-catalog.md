---
order: 2490
---
area: A FIFO (or another non-regular file) in place of a catalog
libniji: Opened non-blocking and treated as absent; `catopen` fails with `EINVAL`, as for a directory.
glibc: `gettext` and `catopen` block forever.
decision: D-7.5, D-7.6
clauses: `s7_7_g_0`, `s7_8_c_p1`, `s7_8_f_0`
