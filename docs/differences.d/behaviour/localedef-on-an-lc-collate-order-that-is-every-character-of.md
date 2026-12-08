---
order: 3200
---
area: `localedef` on an `LC_COLLATE` order that is every character of the charmap in code point order, each weighted by itself (the C.UTF-8 source)
libniji: An `LC_COLLATE` without rules (1530 bytes for UTF-8), item for item by value the installed C.UTF-8's: `strcoll`, `wcscoll`, `strxfrm` and `wcsxfrm` give the installed C.UTF-8's results (code point order; a byte that is no character compares by its byte value, `strxfrm` returns the string). No compat option implemented (COMPAT-46 registered): the result is the installed C.UTF-8 collation (ruling #7942).
glibc: Collation tables for every character (7.2 MB for all of Unicode in UTF-8); on a sample of 60 code points over every plane, 2850 of the 3600 `strcoll`/`wcscoll` pairs differ from the installed C.UTF-8's.
decision: D-31.31; compat flag COMPAT-46 (registered, not implemented)
clauses: `s31_8_c_1`
