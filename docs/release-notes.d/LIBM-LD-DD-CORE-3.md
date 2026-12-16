---
section: changes
---
- **`exp2l` and `exp10l` (D-10.142):** both run in the caller's floating-point environment on the integer kernel
  that `expl` uses, without switching the SSE and x87 control words: about a third fewer instructions per call
  (758 to 509 on the benchmark rows; 104 to 77 ns on Skylake-SP). Results, flags and `errno` are unchanged: still
  correctly rounded in every rounding direction.
