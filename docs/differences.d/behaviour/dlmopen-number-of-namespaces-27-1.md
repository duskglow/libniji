---
order: 3290
---
area: `dlmopen(LM_ID_NEWLM, …)`: the number of namespaces (§27.1)
libniji: No fixed limit: namespace ids go up to 65535, and the namespace table grows in blocks of 256 as namespaces are made (nothing at start). An emptied namespace's id is reused, lowest first.
glibc: At most 16 namespaces (the base one included): the next `LM_ID_NEWLM` fails with `<file>: no more namespaces available for dlmopen(): Invalid argument`; with default tunables a copy of the C library per namespace runs out of static TLS after 12 (black-box probe N-5).
decision: D-27.110 (R14-11 (a)); COMPAT-49 (registered only: no program is known to rely on the limit)
clauses: `s27_1_c_2`
