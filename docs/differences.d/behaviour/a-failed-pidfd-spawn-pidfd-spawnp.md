---
order: 1540
---
area: A failed `pidfd_spawn`/`pidfd_spawnp`
libniji: Closes the pidfd it created.
glibc: Leaves one pidfd open in the caller.
decision: D-18.3
clauses: `s18_4_c_0`, `s18_4_f_0`
