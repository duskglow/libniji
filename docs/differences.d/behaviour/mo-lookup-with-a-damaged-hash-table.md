---
order: 2460
---
area: `.mo` lookup with a damaged hash table
libniji: The sorted originals are searched by binary search; the hash table is never used, so every entry is found.
glibc: The table decides alone: a zeroed table finds nothing, wrong indices make the lookup loop forever.
decision: D-7.5 (decision 2026-10-04)
clauses: `s7_7_c_1`, `s7_7_g_0`
