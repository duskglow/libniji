---
order: 480
---
area: `scanf` with a suppressed conversion, then end of input (`%*d %d` on `5`)
libniji: 0: a suppressed conversion is a conversion (spec §12.7).
glibc: `EOF`.
decision: D-12.13 (spec over reference)
clauses: `s12_7_c_3`
