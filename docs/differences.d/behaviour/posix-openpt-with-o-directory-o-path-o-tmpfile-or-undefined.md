---
order: 1640
---
area: `posix_openpt` with `O_DIRECTORY`, `O_PATH`, `O_TMPFILE` or undefined bits
libniji: `EINVAL`.
glibc: Passed to `open`: `ENOTDIR`, or a descriptor that is not a terminal.
decision: D-19.2
clauses: `s19_4_c_1`, `s19_4_f_0`
