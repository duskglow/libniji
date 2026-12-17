---
order: 2795
---
area: `malloc_trim` after the last live block of an exited thread is freed by another thread
libniji: Returns 1: the trim collects the exited thread's parked cache as its owner, so the slab that block emptied goes to its shard and the trim returns it to the system.
glibc: Returns 0.
decision: D-3.33; §3.2 and malloc_trim(3) (1 if any memory was released); no compatibility option: the 1 reports memory that was released, and keeping it would hold memory for threads that are gone
clauses: `s3_2_c_6`
