---
order: 2880
---
area: `utimensat(AT_FDCWD, NULL, times, 0)`
libniji: -1 `EFAULT`, the kernel's answer (utimensat(2): `dirfd` is `AT_FDCWD` and `pathname` is NULL).
glibc: -1 `EINVAL`.
decision: §13.7 (thin; the kernel decides)
clauses: `s13_7_c_5`
