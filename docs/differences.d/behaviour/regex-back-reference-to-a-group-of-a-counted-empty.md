---
order: 1730
---
area: Regex back-reference to a group of a counted empty repetition (`(){2}\1` on an empty string, `(a*){2}\1` on `aa`)
libniji: The match is found (§14.9: the leftmost-longest match).
glibc: No match (O1).
decision: D-14.4
clauses: `s14_9_c_1_2`, `s14_9_g_0`
