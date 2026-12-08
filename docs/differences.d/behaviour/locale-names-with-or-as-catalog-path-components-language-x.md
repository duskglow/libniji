---
order: 2520
---
area: Locale names with `/`, `.` or `..` as catalog path components (`LANGUAGE=../x`, `LANG=../x` with `catopen`)
libniji: Never used as a directory: such a `LANGUAGE` element, and an `NLSPATH` or default template that would substitute such a value, are skipped.
glibc: Used unchecked: they reach directories outside the bound or template directory, also in a set-user-ID program for `catopen`'s default templates.
decision: D-7.5, D-7.6, D-7.12 (owner ruling 2026-10-04)
clauses: `s7_7_c_0`, `s7_7_c_3`, `s7_8_c_0`, `s1_1_g_4`
