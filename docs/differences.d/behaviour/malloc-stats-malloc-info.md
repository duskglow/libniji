---
order: 2750
---
area: `malloc_stats`, `malloc_info`
libniji: One `Arena 0` / one `<heap nr="0">` for the whole heap, an empty `<sizes>`, neutral numbers.
glibc: One per arena, free chunks by size.
decision: D-3.4
clauses: `s3_2_c_4`, `s3_2_c_5`
