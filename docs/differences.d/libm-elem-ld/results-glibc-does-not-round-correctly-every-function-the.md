---
order: 10
---
case: Results glibc does not round correctly (every function; the directed modes above all)
libniji: Correctly rounded in every mode, including the tiny and huge arguments whose value lies just beside a representable one (`sinl(2^-16445)` downward = +0, `cosl(tiny)` downward = 1 − 2^-64).
glibc: Up to 4.5 ulp off on the random sample (`asinhl`, `sinhl`, `tanhl`, `atanhl` in the directed modes), 2.5 ulp in round-to-nearest (`asinhl`); tiny arguments return the operand or 1 in every mode. Measured below.
decision: D-10.3, D-10.19 (s10_3_c_0) No compatibility option (owner 2026-11-05): a switch back to the reference's less accurate results for a marginal speed gain is not offered.
