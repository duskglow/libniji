---
order: 2740
---
area: `mallinfo2`/`mallinfo` fields
libniji: Neutral: `arena` small-block segments, `hblks`/`hblkhd` large blocks, `uordblks` bytes in use (large blocks included), `fordblks` free bytes held, `keepcost` bytes in empty slabs; the arena-specific fields 0.
glibc: The arenas' bookkeeping (`uordblks` without the mmapped blocks).
decision: D-3.4
clauses: `s3_2_c_2`, `s3_2_c_3`
