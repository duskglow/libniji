---
section: changes
---
- **Faster `dlopen` and first `dlsym`:** the dynamic loader keeps what it derived about each start-time object
  (its headers, dynamic array, symbol tables and `DT_SONAME`) for the life of the process, so the first `dlsym` or
  `dlopen` no longer reads the loaded objects again, and a `dlopen` checks only the new objects' symbol versions.
  Opening 52 common libraries one after another takes about half the instructions it did (29.8 to 16.0 million).
  A `dlopen`ed object mapped between the segments of the program or of `ld.so` is now always taken for itself (for
  its `RUNPATH`, `$ORIGIN` and `RTLD_NODELETE` pin), never for the object around it.
