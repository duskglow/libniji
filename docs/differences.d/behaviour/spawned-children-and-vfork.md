---
order: 1570
---
area: Spawned children and `vfork`
libniji: `clone3(CLONE_VFORK)` without `CLONE_VM`: the child has copy-on-write memory. Correct programs cannot tell.
glibc: Shared memory.
decision: D-18.1, D-18.3
clauses: `s18_2_c_3`, `s18_4_c_0`
