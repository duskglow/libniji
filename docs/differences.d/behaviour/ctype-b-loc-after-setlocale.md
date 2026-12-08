---
order: 130
---
area: `__ctype_b_loc` after `setlocale`
libniji: Every thread using the global locale sees the new tables at once, through pointers it fetched before and through `isalpha`, `toupper`, ... (D-5.5).
glibc: Other threads keep the old tables (spec/behaviour/ctype-words.md, observation 4).
decision: D-7.8, D-5.5
clauses: no clause ID (§5.1 `__ctype_b_loc`), `s5_1_c_0`, `s7_1_c_p1`, `s7_2_t_0`
