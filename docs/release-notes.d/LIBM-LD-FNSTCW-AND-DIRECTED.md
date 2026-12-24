---
section: changes
---
- **`long double` math entries (`fnstcw`, `powl`, `atan2l`; D-X.44, D-10.140):** x87 rounding-direction reads now use
  inline `fnstcw` instead of an out-of-line call, and `powl`/`powf64x` and `atan2l`/`atan2f64x` now run their fast
  tiers in place under directed rounding modes and non-default MXCSR whenever exceptions are masked.
