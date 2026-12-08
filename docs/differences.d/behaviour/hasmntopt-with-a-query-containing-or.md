---
order: 2260
---
area: `hasmntopt` with a query containing `=` or `,`
libniji: A query with `=` names one option exactly (`size=` does not find `size==1`); a query with a comma finds nothing. A NULL argument is NULL with `EINVAL`.
glibc: Matches the query as a prefix followed by `=`, `,` or the end, also across options; no defined result for a NULL `mnt_opts`.
decision: D-13.15
clauses: `s13_13_c_3`
