---
order: 1060
---
area: `fileno` of a stream without a descriptor (memory, cookie)
libniji: -1 with `errno` `EBADF`, as §12.2 says.
glibc: -1, `errno` unchanged.
decision: §12.2
clauses: `s12_2_c_5`
