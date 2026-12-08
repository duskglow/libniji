---
order: 860
---
area: `mktime` with `tm_isdst = -1` in a repeated hour
libniji: The first occurrence, always. Gain: the answer does not depend on earlier calls (one rule for the edge case), so a result can be reproduced from its inputs alone.
glibc: Depends on the previous `mktime` call of the process.
decision: D-23.5
clauses: `s23_5_c_2`
