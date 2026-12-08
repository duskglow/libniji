---
order: 2790
---
area: `malloc_trim` when nothing is released (all blocks live, a second call)
libniji: Returns 0.
glibc: Returns 1.
decision: §3.2 and malloc_trim(3) (three-way: the spec and the documentation agree)
clauses: `s3_2_c_6`
