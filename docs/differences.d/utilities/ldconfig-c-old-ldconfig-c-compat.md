---
order: 30
---
area: `ldconfig -c old`, `ldconfig -c compat`
libniji: Refused with a message, exit status not 0, nothing written; `-c new` (the default) works. No compatibility option: libniji's loader reads only the new format (#941).
glibc: Writes a cache in the old format (probe `ldconfig-c-old`).
decision: D-31.6
clauses: `s31_2_f_3`
