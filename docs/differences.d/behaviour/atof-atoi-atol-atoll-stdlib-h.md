---
order: 3260
---
area: `atof`, `atoi`, `atol`, `atoll` (`<stdlib.h>`)
libniji: Declared without `pure`: each may set `errno` (C 7.22.1.1-2 make them the `strtod`/`strtol`/`strtoll` calls, which set `ERANGE`), so a caller's `errno` test after the call is kept at every optimization level, and a call whose result is discarded gives no `-Wunused-value` warning. No compatibility option: the attribute lets the compiler drop or move a call that sets `errno`, so restoring it restores a wrong `errno` reading.
glibc: Declared `pure`: at `-Os` (where no inline body applies) an object folds an `errno` test after the call, and a discarded call warns (black-box probe of objects).
decision: D-X.158
clauses: no clause ID (C 7.22.1.1-2)
