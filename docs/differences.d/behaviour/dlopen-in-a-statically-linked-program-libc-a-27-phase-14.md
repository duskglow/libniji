---
order: 2990
---
area: `dlopen` in a statically linked program (`libc.a`; §27, phase 14)
libniji: Fails cleanly: `dlopen` returns `NULL` and `dlerror()` returns a text; `dlsym`/`dlvsym` fail the same way. Never a crash, never an undefined symbol at link time. A later phase-14 story (DL-16S) loads objects there.
glibc: The shared object is loaded (the static link warns that the run time needs the shared libraries of the glibc used for linking).
decision: D-27.33 (ruling #5005); compatibility option registered, not implemented: COMPAT-22
clauses: `s27_1_c_1`
