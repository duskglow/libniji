---
order: 1900
---
area: `wordexp` with `WRDE_NOCMD`
libniji: Detection is syntactic and fails closed: any command substitution in the words gives `WRDE_CMDSUB`, including `${X:-$(cmd)}` whether or not `X` is set and a backquote inside `${...}`.
glibc: Misses `${X:-$(cmd)}` when `X` is set (the substitution is not reached); never treats a backquote inside `${...}` as one.
decision: D-14.5 (owner ruling)
clauses: `s14_10_c_2`, `s14_10_f_0`
