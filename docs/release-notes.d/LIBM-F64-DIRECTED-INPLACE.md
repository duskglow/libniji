---
section: changes
---
- **`log` in directed rounding modes (D-10.143):** on CPUs with FMA, `log` runs in the caller's rounding direction
  without switching MXCSR to round to nearest and back. Upward, downward and toward zero now cost about as much as
  round to nearest (110 against 282 instructions per call on the benchmark rows; about 42 against 220 cycles on
  Skylake-SP). Results, flags and `errno` are unchanged: still correctly rounded in every rounding direction.
