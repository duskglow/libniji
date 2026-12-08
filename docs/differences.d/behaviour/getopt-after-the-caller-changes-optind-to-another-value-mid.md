---
order: 390
---
area: `getopt` after the caller changes `optind` to another value mid-parse
libniji: Continues from that element, forgetting the position inside a cluster and the skipped operands.
glibc: Not observed.
decision: D-1.6
clauses: `s1_6_c_0`, `s1_6_g_3`
