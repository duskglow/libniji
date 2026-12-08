---
section: known-limitations
---
- **`dlmopen` and the C library (D-27.110):** every namespace shares the one `libc.so.6` of the process (its heap,
  stdio, `errno`, locale and `environ`), where the reference loads a copy per namespace; `dl_iterate_phdr` lists the
  objects of every namespace. See docs/differences-from-glibc.md.
