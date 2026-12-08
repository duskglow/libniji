---
order: 1930
---
area: `wordexp`: results of unquoted expansions (`$G` with `G='w*'`, `$(echo 'w*')`)
libniji: Expanded as pathnames after field splitting (XCU 2.6, §14.10).
glibc: Left as they are; only the word's own text is expanded.
decision: D-14.5 (spec and POSIX agree)
clauses: `s14_10_c_4`
