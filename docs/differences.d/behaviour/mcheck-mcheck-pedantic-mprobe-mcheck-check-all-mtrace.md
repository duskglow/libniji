---
order: 2600
---
area: `mcheck`, `mcheck_pedantic`, `mprobe`, `mcheck_check_all`, `mtrace`, `muntrace`
libniji: Work in the C library itself: `mcheck` before the first allocation returns 0 and checks every block of the `malloc` family (16 guard bytes before, 8 after, a table of live and freed blocks); `mtrace` logs to the file `MALLOC_TRACE` names (read with `secure_getenv`). What the reference does only with `libc_malloc_debug.so` preloaded.
glibc: Without the preloaded library: `mcheck` returns -1, `mprobe` `MCHECK_DISABLED`, `mtrace` writes nothing.
decision: D-3.5 (owner ruling 2026-10-04)
clauses: `s3_3_c_1`, `s3_3_c_2`, `s3_3_c_3`, `s1_1_g_4`
