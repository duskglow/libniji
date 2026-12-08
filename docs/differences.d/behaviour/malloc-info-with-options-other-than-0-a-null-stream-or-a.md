---
order: 2760
---
area: `malloc_info` with options other than 0, a NULL stream, or a stream that fails
libniji: -1 with `errno` `EINVAL` (options, NULL) or the stream's error.
glibc: Returns 22 (`EINVAL` itself) with `errno` untouched; returns 0 when the write fails; no defined result for NULL.
decision: §3.2 (owner ruling 2026-10-04) and malloc_info(3)
clauses: `s3_2_c_5`
