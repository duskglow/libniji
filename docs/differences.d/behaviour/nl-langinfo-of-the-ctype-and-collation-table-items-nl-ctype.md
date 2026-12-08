---
order: 110
---
area: `nl_langinfo` of the ctype and collation table items (`_NL_CTYPE_CLASS`, `_NL_CTYPE_TOUPPER`, `_NL_COLLATE_*` tables, ...)
libniji: `""` (the items are not recorded: they are addresses of glibc's own tables).
glibc: Pointers to those tables (or NULL).
decision: D-7.10
clauses: `s7_4_c_2`
