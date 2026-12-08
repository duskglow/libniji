---
order: 1050
---
area: `snprintf` and the other printf forms into a caller's buffer
libniji: Allocate while formatting (the format is parsed into heap tables), so they fail with `ENOMEM` when no memory can be mapped. A known characteristic, accepted by the owner (2026-10-02); the spec does not promise allocation-free formatting.
glibc: Format small results without allocating.
decision: D-12.12
clauses: `s12_6_c_r4`, `s12_6_f_2`
