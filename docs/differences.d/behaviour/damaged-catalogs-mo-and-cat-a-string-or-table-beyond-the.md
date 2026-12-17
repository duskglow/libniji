---
order: 2480
---
area: Damaged catalogs (`.mo` and `.cat`): a string or table beyond the file, a plane size or depth of 0
libniji: Not a catalog: a `.mo` is skipped (untranslated), `catopen` fails with `EINVAL`. A file whose last byte is not a NUL is still used, as if a NUL followed it.
glibc: No defined result.
decision: D-7.5, D-7.6
clauses: `s7_7_g_0`, `s7_8_c_p1`, `s7_8_f_0`
