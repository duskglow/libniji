---
order: 2610
---
area: `mprobe` and `free` of a block already freed, with `mcheck`
libniji: `MCHECK_FREE`, and the second `free` does nothing when `abortfn` returns.
glibc: (Preloaded library) `MCHECK_HEAD`; no defined result for the second `free`.
decision: §3.3 and mcheck(3) (three-way: the spec and the documentation agree)
clauses: `s3_3_c_2`
