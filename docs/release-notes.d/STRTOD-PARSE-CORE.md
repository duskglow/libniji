---
section: changes
---
- **One fast float-parse core for `strtof`, `strtod`, `strtold`, their wide forms and scanf:** a decimal number is
  read in one pass and settled by Clinger's exact fast path or a 128-bit power-of-five product (after Eisel and
  Lemire) in every rounding mode, for `float`, `double` and `long double`; only inputs these cannot settle take the
  big-number path. Results, `errno`, the raised exceptions, hexadecimal input, `inf`/`nan` and the locale's radix
  are unchanged. The separate short-input path of `strtod` is gone.
