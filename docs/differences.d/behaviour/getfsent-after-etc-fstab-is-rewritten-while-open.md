---
order: 2300
---
area: `getfsent` after `/etc/fstab` is rewritten while open
libniji: Reads the file as it is now, at the enumeration's offset.
glibc: Returns lines from its buffer of the old content.
decision: D-13.15
clauses: `s13_13_c_4`
