---
order: 490
---
area: `scanf` `%l[` from byte input containing an invalid byte
libniji: Fails the conversion with `EILSEQ`, keeping what was stored, like `%ls`.
glibc: Counts it, skips one output slot and terminates after it.
decision: D-12.13
clauses: `s12_7_c_3`, `s12_7_g_0`
