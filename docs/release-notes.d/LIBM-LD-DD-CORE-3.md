---
section: changes
---
- **`exp2l` and `exp10l` (D-10.142):** both run in the caller's floating-point environment on the integer kernel
  that `expl` uses, without switching the SSE and x87 control words: about 30% fewer instructions per call
  (758 to 529 on the benchmark rows). Results, flags and `errno` are unchanged: still correctly rounded in every
  rounding direction.
