---
order: 1680
---
area: Regex subexpression selection (`regexec` `pmatch`)
libniji: POSIX XBD 9.1 (§14.9; owner ruling): each subexpression, left to right, matches the longest string consistent with the whole match: `(a\|ab)(c\|bcd)(d*)` on `abcd` gives `(0,2)(2,3)(3,4)`, whatever the order of the alternatives.
glibc: Alternation priority: `(0,1)(1,4)(4,4)`, which changes when the alternatives are swapped (category I1 of `spec/behaviour/regex-submatch-analysis.md`).
decision: D-14.4
clauses: `s14_9_c_1_2`, `s14_9_g_0`
