---
section: changes
---
- **Locale facts derived once (EBC-DERIVE-ONCE):** the facts `strptime`, `strftime`, the wide `strtod`/`wcstol`
  family and the wide `scanf` read from a locale (`LC_TIME`'s string encoding, eras and alternative digits;
  `LC_NUMERIC`'s wide radix and thousands separator) are derived once per locale, at the first call that needs
  them, not on every call (`setlocale` and `newlocale` do no extra work); `strptime("2024-01-02", "%Y-%m-%d", ...)` executes fewer instructions per call.
  Results are unchanged.
