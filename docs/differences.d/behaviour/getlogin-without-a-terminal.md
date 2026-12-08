---
order: 1250
---
area: `getlogin` without a terminal
libniji: `ENXIO`, as the spec says; the terminal is the first of fds 0, 1, 2.
glibc: `ENOTTY`; stdin only (its man page calls this a bug).
decision: D-17.8 (spec over reference)
clauses: `s17_5_c_1`, `s17_5_f_0`
