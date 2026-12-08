---
order: 2940
---
area: Regex `^(.?)(.?).?\2\1$` (ERE) on `ab`
libniji: No match: no choice of the groups makes the text end where `$` needs it (the pre-optimization engine agrees; validation corpus, TEST thread 2026-10-05).
glibc: An empty match at 0, although `$` cannot match at offset 0 of `ab` (a glibc defect).
decision: D-14.4
clauses: `s14_9_g_0`
