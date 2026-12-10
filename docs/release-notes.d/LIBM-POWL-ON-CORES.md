---
section: changes
---
- **Faster `powl`:** `powl` now builds on the `long double` logarithm and exponential kernels, with an error bound
  that grows with `|y·ln x|`, and uses the 384-bit arithmetic only for subnormal results and the rare argument
  whose correctly rounded result those kernels cannot settle (none in 4·10^6 random calls). Results are unchanged:
  correctly rounded in every rounding mode, as before (D-10.138).
