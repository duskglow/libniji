---
order: 1550
---
area: `pclose` of a stream not from `popen`
libniji: Closes it and fails with `ECHILD` (pclose(3): no child status).
glibc: Returns 0.
decision: D-18.5
clauses: `s18_7_c_2`
