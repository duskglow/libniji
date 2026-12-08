---
order: 2350
---
area: `newlocale` returning `NULL` for an unknown locale name, or for `""` with an environment that names one
libniji: `errno` is `ENOENT` in every such row (POSIX: `ENOENT` when the locale data is not available).
glibc: `errno` was seen left 0 in some rows (an unknown name loaded into a base; `""` with an unknown locale in the environment; probe rows in `spec/behaviour/newlocale-mask.md` and `newlocale-mask.glibc.txt`).
decision: D-7.17, NEWLOCALE-ENOENT-ROW (ruling #5424; compat flag: COMPAT-27, registered, not implemented)
clauses: `s7_3_f_0`
