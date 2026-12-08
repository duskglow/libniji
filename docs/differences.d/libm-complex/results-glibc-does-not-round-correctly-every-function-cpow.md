---
order: 10
---
case: Results glibc does not round correctly (every function; `cpow` above all, up to 2.7·10^5 ulp; the directed modes)
libniji: Each part correctly rounded in every mode; exact parts exact (`csqrt(3 + 4i)` = 2 + i, `clog10(6 + 8i)` = 1, `cpow(1 + i, 2)` = 2i, `cpow(−8, 1/3)`'s angle, `(1 + i)^(10^10)` real).
glibc: Up to 4.9 ulp off in round-to-nearest on the random sample (`cpow` far more), constants of the special values not rounded in the current direction (`cargf(−∞ + i∞)` upward two units above the correctly rounded 3π/4).
decision: D-10.3, D-10.17 (s10_5_c_0) No compatibility option (owner 2026-11-05): a switch back to the reference's less accurate results for a marginal speed gain is not offered.
