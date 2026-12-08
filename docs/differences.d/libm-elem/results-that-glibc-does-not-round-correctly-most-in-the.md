---
order: 10
---
case: Results that glibc does not round correctly (most in the directed modes)
libniji: Correctly rounded in the current mode.
glibc: Up to 3 ulp off; in directed modes often the round-to-nearest result (`sin`, `cos`, `tan`, `atan`, `atan2` at about half of all arguments; `exp10f(2)` upward = 100 + 1 ulp; `tanh(−huge)` upward = −1). Measured below.
decision: D-10.3, D-10.13 (s10_3_c_0) No compatibility option (owner 2026-11-05): a switch back to the reference's less accurate results for a marginal speed gain is not offered.
