---
section: changes
---
- **`LD_DEBUG=libs` (D-27.123):** the loader's `LD_DEBUG=libs` (and `all`) now prints each library
  search: the lists it reads (`DT_RPATH`, `LD_LIBRARY_PATH`, `DT_RUNPATH`, the cache, the default
  directories), every path it tries and the result. For `libc.so.6` and libniji's other own
  libraries it says that only `LD_LIBRARY_PATH` and libniji's own library directory are searched,
  never `DT_RPATH` or `DT_RUNPATH` (docs/differences-from-glibc.md). Ignored in secure mode.
