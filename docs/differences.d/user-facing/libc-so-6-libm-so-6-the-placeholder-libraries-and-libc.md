---
order: 170
---
area: `libc.so.6`, `libm.so.6`, the placeholder libraries and `libc_malloc_debug.so.0` needed by soname from a program or library whose `DT_RPATH` or `DT_RUNPATH` names a directory holding that file (§27.1; R14-3 (a), threat-model rule 9)
libniji: These sonames resolve to libniji's own `<prefix>/<libdir>` before any search: `DT_RPATH`, `DT_RUNPATH`, the cache and the default directories are never searched for them, so an object's search list cannot load a second C library into a process. Outside secure mode `LD_LIBRARY_PATH` still comes first (for testing a libc build), and a `DT_NEEDED` or `dlopen` naming the file by path loads that path. When `<prefix>/<libdir>` has no such file, the start fails with `libc.so.6: cannot open shared object file`. Gain: security (one C library per process, the one installed with the loader). Registered flag: COMPAT-37 (registration only; ignored in a secure process)
glibc: The `DT_RPATH` or `DT_RUNPATH` directory supplies the file, as for any other soname (black-box probe, both tags, DL-RUNPATH-2)
decision: D-27.16, D-X.95; ruling #7280
clauses: `s27_1_c_1_1`; `search_pinned_sonames` in `crates/ld/tests/search_cache.rs`
