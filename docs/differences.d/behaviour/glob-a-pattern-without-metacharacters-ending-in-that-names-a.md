---
order: 2060
---
area: `glob`: a pattern without metacharacters ending in `/` that names a file or a dangling link (`file1/`)
libniji: `GLOB_NOMATCH` (the kernel: `ENOTDIR`/`ENOENT`).
glibc: The name without the slash.
decision: phase 12 (kernel)
clauses: `s14_8_c_0`, `s14_8_f_0`
