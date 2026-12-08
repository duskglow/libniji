---
order: 2730
---
area: `mallinfo` above `INT_MAX`
libniji: Saturates at `INT_MAX`.
glibc: The low 32 bits (negative).
decision: D-3.4
clauses: no clause ID (§3.2 `mallinfo`), `s3_2_c_3`
