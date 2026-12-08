---
order: 2170
---
area: `fts` with `FTS_NOCHDIR` or `FTS_LOGICAL` on a tree deeper than `PATH_MAX`
libniji: Walked whole (the walk is descriptor-relative in every mode), holding one descriptor per directory level.
glibc: The entry whose path outgrows `PATH_MAX` is `FTS_NS` (`ENAMETOOLONG`) and not entered.
decision: D-13.4
clauses: `s13_3_c_4`, `s13_3_f_0`
