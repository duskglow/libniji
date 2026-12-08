---
order: 40
---
case: `canonicalizel` of an x87 pseudo-denormal
libniji: Stores the canonical encoding of its value and returns 0 (the spec, the manual).
glibc: Returns 1 and stores nothing.
decision: D-10.10 (s10_2_t_r16; three-way: the spec and the manual agree)
