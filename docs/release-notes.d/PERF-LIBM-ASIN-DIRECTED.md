---
section: changes
---
- **Faster `asin`, `acos`, and directed-rounding `pow`/`sin`/`cos`/`tan`/`sinf`/`cosf`/`tanf`:** `asin` and `acos`
  now use a direct division-free polynomial and half-angle square-root quick tier (zero divisions; one `sqrtsd` above
  `0.5`), falling back to the double-double `atan` path only on near-halfway cases. `pow`, `sin`, `cos`, `tan`,
  `sinf`, `cosf`, and `tanf` now run their fast tiers in place under directed rounding modes (`FE_DOWNWARD`,
  `FE_UPWARD`, `FE_TOWARDZERO`) when exceptions are masked and DAZ/FTZ are off, with two-ended rounding tests keeping
  every result correctly rounded without switching MXCSR or falling through to the slow paths.
