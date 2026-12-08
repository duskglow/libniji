---
order: 60
---
area: IFUNC resolvers in a `dlopen` that fails (§27, phase 14 DL-16a; probe P-10)
libniji: A failing `dlopen` runs no foreign code: every symbol of the whole new set is resolved and its versions checked before any IFUNC resolver is called, so a set that fails (an undefined symbol, a version, a missing object) runs no resolver and no constructor, whatever the order of its objects. Gain: a failed `dlopen` leaves no trace. Registered flag: pending record `records/compat/COMPAT-23.toml` (id assigned by the coordinator)
glibc: With `RTLD_NOW`, a set whose dependency list puts an IFUNC-defining object before an object with an undefined symbol fails, and the IFUNC object's resolver has run; with the other order it has not; no constructor runs (black-box probe P-10)
decision: D-27.31; ruling #5125
clauses: `s27_1_f_0`
