---
order: 60
---
behaviour: `step`, `advance` (`<regexp.h>`, compat-only)
now: Return 0 (no match) for every argument and leave `loc1`, `loc2` and `locs` untouched; the exported objects are unchanged. No compatibility option: the interface is obsolete and a program that needs a matcher uses `regcomp`/`regexec` (D-29.3).
decision: owner ruling R6, 2026-11-04
clauses: `s29_4_c_0`
