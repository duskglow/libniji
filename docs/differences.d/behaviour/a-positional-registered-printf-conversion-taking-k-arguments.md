---
order: 530
---
area: A positional registered printf conversion taking k arguments (`%2$T`)
libniji: Reads arguments p to p+k-1; `parse_printf_format` counts them.
glibc: Counts only position p and passes undefined values for the others.
decision: D-12.8
clauses: `s12_11_c_1`, `s12_11_c_2`, `s12_6_c_6`
