---
order: 2240
---
area: `mnt_freq`/`mnt_passno` (and `fs_freq`/`fs_passno`)
libniji: Each read from its own field; a line whose value lies outside `int` is not an entry.
glibc: `passno` is 0 whenever `freq` does not end at a blank; values wrap modulo 2^32.
decision: D-13.15
clauses: `s13_13_c_2`, `s13_13_c_4`
