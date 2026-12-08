---
order: 2020
---
area: `fnmatch` (and `glob`): a `[` that does not begin a valid bracket expression (`[a-`, `[[:alpha]`, `[[=]`, `[[:]`, `[[:foo:]]`)
libniji: Matches itself (XCU 2.13.1; glob(7)); the rest of the pattern is read on.
glibc: Some forms are read as sets, others match nothing.
decision: phase 12 (POSIX)
clauses: `s14_7_c_1`, `s14_8_c_0`
