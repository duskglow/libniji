---
order: 10
---
case: Results glibc does not round correctly (`erf`, `erfc`, `tgamma`, `lgamma`, and the Bessel functions above all, worst at large arguments)
libniji: Correctly rounded in every mode.
glibc: Up to several ulp off in round-to-nearest (`y0` 47 ulp on a random sample), more in the directed modes.
decision: D-10.3, D-10.15 (s10_3_c_r6, s10_3_c_r7) No compatibility option (owner 2026-11-05): a switch back to the reference's less accurate results for a marginal speed gain is not offered.
