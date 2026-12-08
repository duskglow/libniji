---
section: changes
---
- **C headers work inside a C++ program's own `extern "C"` block:** `<math.h>`'s C++ `issignaling`,
  `iscanonical`, `iszero` and `iseqsig` now have C++ linkage of their own, so a C++ file that includes `<math.h>`
  (directly or through its own headers) inside `extern "C" { ... }` compiles, as jemalloc's `src/jemalloc_cpp.cpp`
  does. The C++ `strchr`, `strstr`, `memchr`, `index`, `wcschr` and the other non-const search overloads of
  `<string.h>`, `<strings.h>` and `<wchar.h>` are declarations of the C function: an unoptimised object no longer
  defines its own weak C++ symbol for them.
