---
order: 2090
---
area: `GLOB_MAGCHAR`
libniji: Set when the pattern has a metacharacter anywhere (glob(3)): an unescaped `*`, `?`, or `[` with a `]` after it.
glibc: Only the last component counts, and so does a backslash or a `[` without `]`.
decision: phase 12 (glob(3))
clauses: `s14_8_c_0`, `s14_8_c_4`
