---
order: 2220
---
area: Mount-table line with a NUL byte
libniji: Not an entry: skipped, and the next line is read normally.
glibc: Returns the line cut at the NUL, and loses the line after it.
decision: D-13.15
clauses: `s13_13_c_2`
