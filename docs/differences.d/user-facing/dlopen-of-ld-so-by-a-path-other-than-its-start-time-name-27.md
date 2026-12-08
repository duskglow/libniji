---
order: 70
---
area: `dlopen` of `ld.so` by a path other than its start-time name (§27, phase 14 DL-16a; probe P-13)
libniji: Every path to the start-time `ld.so` (its name, `/lib64/ld-linux-x86-64.so.2`, its real path) gives the start-time handle: a found file is the same object when its `(st_dev, st_ino)` matches, and the loader never maps a second copy of itself. Gain: one loader state per process. Registered flag: pending record `records/compat/COMPAT-24.toml` (ignored in a secure process)
glibc: By its name and by `/lib64/ld-linux-x86-64.so.2`: the start-time handle; by its real path: a different handle, a second object with that `l_name` (black-box probe P-13)
decision: D-27.34 (item 2); ruling #5126
clauses: `s27_1_c_1`
