---
order: 2110
---
area: `GLOB_APPEND` that fails, or without the first call's `GLOB_DOOFFS`
libniji: The earlier results stay (POSIX glob); the vector keeps its layout (`gl_offs`).
glibc: An aborted call frees them; without `GLOB_DOOFFS` `gl_offs` is reset and two earlier results are overwritten.
decision: phase 12 (POSIX)
clauses: `s14_8_c_1`
