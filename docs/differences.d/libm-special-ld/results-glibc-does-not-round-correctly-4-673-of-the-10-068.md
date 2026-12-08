---
order: 10
---
case: Results glibc does not round correctly (4,673 of the 10,068 probed lines; every function, the directed modes above all)
libniji: Correctly rounded in every mode, including tiny arguments whose value lies just inside a short dyadic leading term (`jnl(2, 2^-190)` downward = 2^-383 − 1 ulp, `j1l`, `jnl(3, 3·2^-201)`).
glibc: Up to several ulp off; tiny arguments return the leading term in every mode. Measured below.
decision: D-10.3, D-10.20 (s10_3_c_r6, s10_3_c_r7) No compatibility option (owner 2026-11-05): a switch back to the reference's less accurate results for a marginal speed gain is not offered.
