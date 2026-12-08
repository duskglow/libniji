---
order: 2230
---
area: `fdopen(fd, "a")` on a descriptor without `O_APPEND`
libniji: Sets `O_APPEND` on it and keeps the offset (POSIX fdopen).
glibc: Also sets `O_APPEND`, and moves the offset to the end.
decision: D-12.16 (owner ruling 2026-10-04)
clauses: `s12_2_c_1_1`, `s12_2_c_2`
