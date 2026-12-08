---
order: 1240
---
area: End of a non-`_r` enumeration (`getpwent`, `getgrent`, `getspent`, `getsgent`, `getservent`, `getprotoent`, `getrpcent`, `getaliasent`, `gethostent`, `getnetent`)
libniji: Now follows glibc (owner ruling 2026-10-22, #409): NULL with `errno` unchanged; the `_r` forms return `ENOENT` and leave `errno` unchanged.
glibc: Same (probed).
decision: D-17.3
clauses: `s17_3_c_1`, `s17_3_f_1`
