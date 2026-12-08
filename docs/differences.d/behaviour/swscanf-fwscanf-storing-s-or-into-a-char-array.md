---
order: 470
---
area: `swscanf`/`fwscanf` storing `%s` or `%[` into a `char` array
libniji: One terminating zero byte.
glibc: Two zero bytes (one past the terminator; can overrun a buffer sized for the string).
decision: D-12.13
clauses: `s12_7_c_3`
