---
order: 870
---
area: A POSIX `TZ` rule before 1970
libniji: The rule applies in every year. Gain: correctness (POSIX gives the rule no starting year), and `localtime` and `mktime` stay inverse across 1970.
glibc: The state of 1970 holds for all earlier times.
decision: D-23.6
clauses: `s23_6_c_1`
