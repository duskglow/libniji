---
order: 3030
---
area: `_r_debug`'s `r_version` and size (§27.4)
libniji: `ld.so`'s `_r_debug` is the extended structure: 48 bytes, `r_version` 2, `r_next` (offset 40) null while there is one namespace, as the specification says. A program's copy made at 40 bytes (every program linked against the reference) says version 1, since it has no room for `r_next`; a copy made at 48 says 2. Gain: a debugger that supports namespaces finds the list's end where the structure says, and a program that reads only the 40 bytes it was linked with sees a complete version-1 structure.
glibc: `r_version` is 1 and the object is 40 bytes while the program has no `dlmopen` namespace (black-box probe P-DL23-1)
decision: D-27.62; COMPAT-36 (registered only: no program is known to need version 1)
clauses: `s27_4_c_0`
