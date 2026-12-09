---
order: 3280
---
area: `dlmopen` namespaces and the C library (§27.1)
libniji: One `libc.so.6` per process, listed in every namespace as `ld.so` is: the libraries a namespace loads are its own copies (own data, own lookup scope), and the C library's state (heap, stdio, `errno`, locale, `environ`, `atexit` handlers) is the process's. Gain: the C library's per-thread state lives at fixed offsets of the thread block, which a second copy would share with the first; one copy keeps it coherent, takes no static TLS per namespace and costs nothing at start.
glibc: Each namespace loads its own copy of the C library, with its own heap, `stdout` buffer, locale and `errno` (black-box probe N-4, `tools/probe/dl/namespaces`).
decision: D-27.110 (ruling #9393; no compat option: a second copy of libniji's C library cannot be loaded beside the first; one C library instance per namespace is the future path, plan/ph14/design.md §11a option (c))
clauses: `s27_1_c_2`
