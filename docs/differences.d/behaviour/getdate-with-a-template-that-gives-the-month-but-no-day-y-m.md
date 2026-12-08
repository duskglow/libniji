---
order: 1040
---
area: `getdate` with a template that gives the month but no day (`%Y-%m`)
libniji: The first of the month (POSIX). Gain: correctness and a result that does not depend on the date of the call.
glibc: Another day of that month (the 5th for `2030-06` on 2026-10-24).
decision: D-23.7
clauses: `s23_7_c_3`
