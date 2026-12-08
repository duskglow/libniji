---
order: 150
---
area: `zic` with a symbolic link to a directory below `-d` (an earlier run's, or placed there)
libniji: Follows no symbolic link below the output directory: a name whose directory component is one is not written (a `Can't create directory <name up to it>` error and status 1), so every file zic makes lies under `-d` (D-31.18; a symbolic link at the file itself is replaced, as the reference does). No compatibility option: following the link writes outside the directory the caller named, which D-31.18 rules out for loaded data.
glibc: Writes the zone file through the link, into the directory it points to (black-box probe, glibc 2.39's `zic`).
decision: D-31.18
clauses: `s31_9_c_1`
