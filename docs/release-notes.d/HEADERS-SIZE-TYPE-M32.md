---
section: changes
---
- **Integer typedefs follow the compiler (D-X.290):** `size_t`, `ssize_t`, `wint_t`, the exact-width and
  least-width integer types, `intptr_t`, `uintptr_t`, `intmax_t`, `uintmax_t` and their reserved twins are now
  defined from the compiler's predefined type macros (`__SIZE_TYPE__` and its kin) where the compiler defines them,
  with the previous spelling as the fallback. On x86-64 every type is unchanged; a `gcc -m32` compile that reaches
  libniji's headers now sees `size_t` as `unsigned int`, the same type as the compiler's `<stddef.h>`.
