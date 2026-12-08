---
order: 3000
---
area: `dlsym`, `dlvsym` (and `dlclose`, DL-17) with a handle that `dlopen` did not return, or one already closed (§27)
libniji: Refused: the call fails with a dlerror text and has no other effect. The check is one lookup, not a scan.
glibc: Not defined by the documented interface.
decision: D-27.32 (ruling #5006; no compat option: restoring undefined behaviour, such as a crash, has no value)
clauses: `s27_1_c_3`, `s27_1_c_4`
