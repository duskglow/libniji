---
order: 80
---
area: `iconv -l`
libniji: Lists exactly the names libniji's `iconv` converts: the built-in charsets, the installed charmaps and the listed names that stand for one of them (D-6.20; on Ubuntu 24.04's charmaps 982 of the reference's 1,180 names, the rest being charsets libniji does not convert, plus 26 charmap file names). No compatibility option: a listed name that does not convert would mislead (D-6.8 gives the charset set).
glibc: Lists 1180 names of its conversion modules, `437//` style (probe `iconv-l`).
decision: D-6.8, D-6.20
clauses: `s31_6_g_3`
