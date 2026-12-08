---
order: 1230
---
area: `getgrouplist`/`initgroups` with `+`/`-` group entries
libniji: Skip `+`/`-` entries.
glibc: A `+group` adds GID 0 (`initgroups` then installs the root group).
decision: D-17.3
clauses: `s17_3_c_4`, `s17_2_c_5`
