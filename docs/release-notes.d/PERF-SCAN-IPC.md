---
section: changes
---
- **String and byte scanners (D-4.14, D-4.45):** the x86-64 AVX2 and SSE2 heads and block locators for `strlen`,
  `strnlen`, `rawmemchr`, `memchr`, `memrchr`, `strchr`, `strchrnul`, and `strncmp` now test match masks with
  macro-fused `test`+`jcc` branches and defer bit-scan (`tzcnt`/`bsf`/`bsr`) instructions to the taken hit path,
  eliminating miss-path bit-scan latency while keeping all page-boundary safety invariants intact.
