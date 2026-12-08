---
order: 30
---
case: `finitel` of an x87 unnormal
libniji: 0: not finite, as `isnanl` and `fpclassifyl` (NaN) say.
glibc: 1 (while `isnanl` says NaN).
decision: D-10.10 (s10_1_c_1)
