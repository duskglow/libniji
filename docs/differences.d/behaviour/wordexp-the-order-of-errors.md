---
order: 2010
---
area: `wordexp`: the order of errors
libniji: The whole text is parsed before anything is expanded: a syntax error anywhere (`$U \|`, `$U '` with `WRDE_UNDEF`) comes before an expansion error. `$(case a in a) ...;; esac)` ends at the case pattern's `)` and is `WRDE_BADCHAR`.
glibc: Left to right as it expands (`WRDE_BADVAL` first); `WRDE_SYNTAX` for the `case`.
decision: D-14.5 (owner ruling: syntactic detection first)
clauses: `s14_10_f_0`
