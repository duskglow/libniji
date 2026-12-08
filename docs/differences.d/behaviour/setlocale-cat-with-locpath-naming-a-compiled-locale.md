---
order: 2530
---
area: `setlocale(cat, ".")` with `LOCPATH` naming a compiled locale directory (and the empty candidates of names such as `@x`)
libniji: `NULL`: a name or candidate that is empty, `.` or `..` is never a path component.
glibc: Loads `LOCPATH` itself as the locale `"."` (`..` and names with `/` are rejected).
decision: D-7.7 (owner ruling 2026-10-04)
clauses: `s7_2_c_0`, `s7_2_f_0`
