---
order: 2250
---
area: `addmntent` with an empty string or a source starting with `#`, or a NULL string
libniji: Returns 1 with `EINVAL` and writes nothing (the line would not read back as the entry).
glibc: Writes the line (`    0 0`; a comment); no defined result for NULL.
decision: D-13.15
clauses: `s13_13_c_3`
