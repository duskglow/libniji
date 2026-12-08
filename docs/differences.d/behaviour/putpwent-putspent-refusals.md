---
order: 1210
---
area: `putpwent`/`putspent`/... refusals
libniji: Always `EINVAL`; a newline in a field is refused.
glibc: `errno` set only for a NULL record or a colon in the name; a newline written as a space.
decision: D-17.3
clauses: `s17_3_c_3`, `s17_4_c_0`
