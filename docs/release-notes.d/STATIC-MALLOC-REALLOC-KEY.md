---
section: changes
---
- **A statically linked program that replaces the malloc family gets the library's own allocations too (D-X.156,
  D-X.220):** when the program defines `realloc` (the GNU C Library manual's minimum replacement set is `malloc`,
  `free`, `calloc` and `realloc`), the library's internal allocations (`opendir`, `qsort`'s buffer, `setlocale`, ...)
  go through the program's functions, as they already did in a dynamic program. The link decides it, so start-up
  runs no extra instruction; a static program that does not define `realloc` keeps the library's own allocations in
  the library, and each of its `realloc` calls costs one more instruction (a jump).
