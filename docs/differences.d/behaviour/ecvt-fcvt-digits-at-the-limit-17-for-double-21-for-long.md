---
order: 210
---
area: `ecvt`/`fcvt` digits at the limit (17 for `double`, 21 for `long double`)
libniji: Every digit correctly rounded from the exact binary value (`ecvt(1/3, 17)` is `33333333333333331`), as §8.4 and ecvt(3) ("the low order digit is rounded") say.
glibc: The last digit is not always rounded (`33333333333333330`).
decision: D-8.10 (spec §8.4, milestone 3)
clauses: `s8_4_c_2`, `s8_4_g_0`
