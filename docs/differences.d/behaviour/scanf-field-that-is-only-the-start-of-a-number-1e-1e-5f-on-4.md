---
order: 1090
---
area: `scanf` field that is only the start of a number (`"1e"`, `"1e+"`, `%5f` on `"4.9e-324"`)
libniji: Consumes the field and fails (a matching failure), as the spec's §12.7 guarantee says.
glibc: Converts the number at the start of the field (`1`, `4.9`) and counts it.
decision: D-12.13
clauses: `s12_7_g_0`
