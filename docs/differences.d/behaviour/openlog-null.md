---
order: 2380
---
area: `openlog(NULL, …)`
libniji: Uses the program name, also after an earlier `openlog` with another ident (openlog(3)).
glibc: Keeps the previous ident.
decision: D-26.2 (owner ruling 2026-10-04)
clauses: `s26_1_c_1`
