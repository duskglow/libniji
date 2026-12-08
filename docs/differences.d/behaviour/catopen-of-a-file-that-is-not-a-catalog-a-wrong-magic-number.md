---
order: 2560
---
area: `catopen` of a file that is not a catalog (a wrong magic number, tables or strings beyond the file)
libniji: -1 with `EINVAL`.
glibc: -1 with `errno` left 0.
decision: §7.8 and C0.1 (three-way: the spec and POSIX agree that a failure sets `errno`)
clauses: `s7_8_c_p1`, `s7_8_f_0`
