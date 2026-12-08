---
order: 3280
---
area: `strptime` `%Ey`, `%OH`, `%Od` and the other `E`/`O` conversions in a locale with no alternative for them (`C`, `C.UTF-8`)
libniji: Reads them as the unmodified conversions (`%Ey` as `%y`: `"24"` gives year 2024), as POSIX says for a locale without the alternative, so a format that `strftime` prints reads back. Compatibility option registered: `COMPAT-47`.
glibc: `%Ey` fails on every input in these locales, `"24"` included (black-box probe, glibc 2.39).
decision: D-23.7
clauses: `s23_7_c_1`
