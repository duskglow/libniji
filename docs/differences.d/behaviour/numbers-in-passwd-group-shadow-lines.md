---
order: 1180
---
area: Numbers in passwd/group/shadow lines
libniji: Decimal digits only; shadow fields up to `LONG_MAX`.
glibc: Also `+5` and ` 5`; rejects `LONG_MAX` in shadow.
decision: D-17.3
clauses: `s17_3_c_3`, `s17_4_c_0`
