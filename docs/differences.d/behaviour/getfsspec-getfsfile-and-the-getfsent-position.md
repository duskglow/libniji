---
order: 2280
---
area: `getfsspec`, `getfsfile` and the `getfsent` position
libniji: Read `/etc/fstab` through their own descriptor; the enumeration's position does not move.
glibc: Move it past the entry found, or to the end when none is found.
decision: D-13.15
clauses: `s13_13_c_4`
