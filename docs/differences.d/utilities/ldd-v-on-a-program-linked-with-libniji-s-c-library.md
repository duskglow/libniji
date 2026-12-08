---
order: 50
---
area: `ldd -v` on a program linked with libniji's C library
libniji: `Version information:` lists the version needs each listed object records in `DT_VERNEED`: libniji's `libc.so.6` needs no versions of the loader, so it has no block, and libniji's `libm.so.6` lists only its own needs (`GLIBC_2.14` and `GLIBC_2.2.5` of `libc.so.6`). No compatibility option: the blocks report what the installed objects record, and the objects' needs are part of their ABI, not of ldd.
glibc: `libc.so.6` has a block naming the versions of the loader it needs.
decision: D-31.15
clauses: `s31_3_g_1`
