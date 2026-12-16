---
order: 2795
---
area: `malloc_trim` after the last live block of an exited thread is freed by another thread
libniji: Returns 1: the thread's slabs were handed back when it exited, so the slab that block emptied is returned to the system by the trim.
glibc: Returns 0.
decision: D-3.33; §3.2 and malloc_trim(3) (1 if any memory was released); no compatibility option: the 1 reports memory that was released, and keeping it would hold memory for threads that are gone
clauses: `s3_2_c_6`
