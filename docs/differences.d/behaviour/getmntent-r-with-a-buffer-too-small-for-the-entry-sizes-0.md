---
order: 2210
---
area: `getmntent_r` with a buffer too small for the entry (sizes 0 and 1 included)
libniji: NULL with `ERANGE`; nothing is written and the stream is back at the start of the line, so a larger buffer returns it. A negative size is `EINVAL`. The buffer holds only the four strings.
glibc: Silently returns what fits of the line and drops the rest; sizes 0 and -1 return NULL with `errno` 0, as at the end. The buffer holds a copy of the line.
decision: D-13.15
clauses: `s13_13_c_2`
