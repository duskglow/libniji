---
order: 3300
---
area: `dl_iterate_phdr` with `dlmopen` namespaces (§27.1)
libniji: Every loaded object of every namespace, each once (the shared C library and `ld.so` once), whichever namespace calls. Gain: an unwinder or profiler that walks `dl_iterate_phdr` from one namespace finds the objects of the others, as `_dl_find_object` and `dladdr` do.
glibc: Called from the program, only the base namespace's objects, before and after a `dlmopen` (black-box probe N-9).
decision: D-27.110; COMPAT-50 (registered only: a flag would list the caller's namespace only)
clauses: `s27_1_c_8`
