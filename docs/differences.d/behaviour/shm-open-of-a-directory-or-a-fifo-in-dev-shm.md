---
order: 2430
---
area: `shm_open` of a directory or a FIFO in `/dev/shm`
libniji: `EINVAL`; the open never blocks.
glibc: A directory opens read-only; a FIFO blocks until a writer comes.
decision: D-25.2
clauses: `s25_4_c_0`
