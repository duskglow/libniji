---
order: 10
---
case: Results that differ from the correctly rounded value (`_Float128` elementary and special functions; `lgamma` 66.1% to `erfc` 99.1% identical in round to nearest on the special-function sample; up to 4.9 ulp in round to nearest (`y0`) and 34.4 ulp toward zero (`y1`))
libniji: Correctly rounded in every mode (largest error 0.500 ulp in round to nearest, 1.000 in the directed modes).
glibc: Not always correctly rounded; measured as stated.
decision: D-10.3, D-10.15, D-10.19 (s10_3_c_r6, s10_3_c_r7). No compatibility option (owner 2026-11-05): a switch back to the reference's less accurate results for a marginal speed gain is not offered.
