---
order: 1700
---
area: Regex group nested in a repetition whose last iteration skipped it (`((a)\|b)+` on `ab`)
libniji: -1 (`regexec`'s reporting rules).
glibc: Keeps the value from the earlier iteration: `(0,1)` (I3).
decision: D-14.4
clauses: `s14_9_c_1_2`, `s14_9_g_0`
