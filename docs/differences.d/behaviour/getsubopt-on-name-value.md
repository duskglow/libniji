---
order: 240
---
area: `getsubopt` on `name=value`
libniji: Overwrites the `=` with a terminator, as the spec's §1.6a says (`*valuep` is the same either way).
glibc: Leaves the `=`, so the suboption reads `name=value`.
decision: D-1.6
clauses: `s1_6a_c_0`
