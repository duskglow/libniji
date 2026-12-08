---
order: 1960
---
area: `wordexp`: forms POSIX does not define (`${#X:-}`), an unterminated `${` (`${U:-a{b}`), an unterminated quote inside `${...}` (`${U:-'}`)
libniji: `WRDE_SYNTAX` (brace levels counted, XCU 2.6.2; wordexp(3)).
glibc: Accepted, with various results.
decision: D-14.5
clauses: `s14_10_f_0`
