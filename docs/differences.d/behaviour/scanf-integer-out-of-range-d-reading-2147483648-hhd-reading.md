---
order: 1070
---
area: `scanf` integer out of range (`%d` reading `2147483648`, `%hhd` reading `300`)
libniji: Stores the type's minimum or maximum.
glibc: Stores the value converted to the type (wrapped), or `LONG_MAX`/`LONG_MIN` converted when the text exceeds `long`. ISO C leaves it undefined; the spec allows either.
decision: D-12.6
clauses: `s12_7_f_0`
