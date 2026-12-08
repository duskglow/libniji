---
order: 410
---
area: `%#g` (the `#` flag with `g`/`G`) after the value rounds up to the next power of ten (`%#.2g` of 99.5, `%#.3g` of 999.5)
libniji: `1.0e+02`, `1.00e+03`: the precision counts significant digits, so P-1 digits follow the point (C99 7.19.6.1). Gain: the output C specifies. Kept by the owner (2026-10-22, #573), who called it borderline.
glibc: `1.e+02`, `1.e+03`: the point with no digit after it. Without a carry (`%#.3g` of 100) both print `100.`.
decision: D-8.11 (3); COMPAT-8 (placeholder, no flag yet)
clauses: `s12_6_c_4`, `s8_4_c_1`; core test `hash_g_carry_keeps_c_digits` (pins libniji's output and notes glibc's); `glibc_diff` excuses only this shape
