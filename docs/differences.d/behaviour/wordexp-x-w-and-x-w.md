---
order: 1890
---
area: `wordexp` `${X:=w}` (and `${X=w}`)
libniji: The value is assigned for the rest of that one call (later references in the same call see it); the environment is never written.
glibc: Sets `X` in the caller's environment.
decision: D-14.7 (owner ruling)
clauses: `s14_10_c_1`
