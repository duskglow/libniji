---
order: 20
---
case: `lgammal(2)` (also `gammal`, `lgammal_r`) rounding downward
libniji: +0, as in every mode (C F.10.5.3: `lgamma(2)` returns +0).
glibc: −0 (`lgamma(2)` and `lgammaf(2)` give +0).
decision: D-10.20 (s10_3_c_r6; three-way: the spec takes Annex F's special cases and C agrees, glibc differs)
