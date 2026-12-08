---
order: 1600
---
area: `ttyname_r` with a buffer of exactly `strlen(name)` bytes
libniji: `ERANGE`, buffer untouched.
glibc: `ENODEV`, and writes into the buffer.
decision: D-19.3
clauses: `s19_3_c_0`, `s19_3_f_3`
