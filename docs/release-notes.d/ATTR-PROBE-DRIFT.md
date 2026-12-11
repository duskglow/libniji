---
section: changes
---
- **`const` and `pure` in the headers match the reference's declarations:** `cos`, `sin`, `tan`, `asinh`, `atan`,
  `cbrt`, `erf`, `tanh`, `fma`, `rint`, `nearbyint` and `nan` (every floating type) are no longer declared `const`,
  and the wide-character classifiers (`iswalpha` and kin, `towlower`, `towupper`) no longer `pure`: these calls may
  set `errno` or depend on the rounding mode or locale, so a build with `-fno-builtin` no longer merges or drops
  them. `htonl`, `htons`, `ntohl`, `ntohs`, `isinf`, `isnan` and the `<stdbit.h>` functions are declared `const`.
  With builtins enabled the compiler's own knowledge of these functions applies as before.
