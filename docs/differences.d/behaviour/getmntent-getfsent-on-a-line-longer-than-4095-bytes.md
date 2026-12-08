---
order: 2200
---
area: `getmntent`, `getfsent` on a line longer than 4095 bytes
libniji: The whole line (no length limit).
glibc: Keeps the first 4095 bytes and silently drops the rest of the line.
decision: D-13.15 (P-lift)
clauses: `s13_13_c_2`, `s13_13_c_4`
