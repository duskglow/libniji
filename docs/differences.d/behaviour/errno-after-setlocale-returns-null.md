---
order: 2360
---
area: `errno` after `setlocale` returns `NULL`
libniji: `ENOENT` for every failure on a name (data not available, a name refused before lookup, the same unknown name again); `EINVAL` for an unknown category. A successful call leaves `errno` unchanged.
glibc: Seen leaving `errno` unchanged when an unknown name fails a second time, `EINVAL` for some refused names (`../x`, a 399-byte name, an incomplete composite name), and `ENOENT` after one successful call (probe rows in `spec/behaviour/setlocale-errno.md`). No compatibility option: POSIX defines no `setlocale` errors and a program cannot rely on the reference's state-dependent value: its `errno` on success depends on process history, so there is no deterministic behaviour an option could select (ruling #5480).
decision: SMOKE-ERRNO-FIXES pending record (ruling #5469)
clauses: `s7_2_f_0`
