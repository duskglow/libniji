---
section: changes
---
- **Wide string functions read only as far as their answer (TEXT-CURSOR, D-4.74):** `wcscmp`, `wcscoll`,
  `wcscoll_l`, `wcscasecmp`, `wcscasecmp_l`, `wcschr`, `wcschrnul`, `wcsspn`, `wcscspn`, `wcspbrk`, `wcstok`, every
  `wcsto*` conversion (with the `_l` and `__isoc23_` names, and `__wcsto*_internal` without grouping) and `strtok`,
  `strtok_r` and `strsep`
  no longer measure the whole string, or the set or delimiter string they are given, before they start: their cost follows the part of the text the answer needs,
  not what comes after it. `wcslen`, `wcsnlen` and the functions that need the whole wide string (`wcscpy`, `wcscat`,
  `wcsdup` and the rest) measure it with a vector scanner (SSE2, AVX2) instead of one unit at a time. Results, end
  pointers and `errno` are unchanged; no read goes past the aligned 64-byte block holding the terminator.
