---
section: changes
---
- **Faster `long double` hyperbolic functions:** `sinhl`, `coshl`, `tanhl`, `asinhl`, `acoshl` and `atanhl` now
  build on the `long double` exponential and logarithm kernels and use the 384-bit arithmetic only for the rare
  argument whose correctly rounded result those kernels cannot settle (0 in 10^6 random arguments per function, 3
  in 10^6 for `acoshl`). They cost about 800-1,050 instructions per call instead of tens of thousands. Results are
  unchanged: correctly rounded in every rounding mode, as before (D-10.137).
