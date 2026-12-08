---
order: 1300
---
area: Files a lookup leaves
libniji: The second name-service lookup of a user's process (the first goes to the sources) creates `/dev/shm/niji-nscache-<euid>` (8 MiB, sparse; mode 0600), the user's shared cache region, unless the process is in secure mode, the file there is not trusted, or the cache is disabled (`NIJI_NSCACHE=0`, `niji_nscache_enable(0)`).
glibc: None.
decision: D-16.10
clauses: `s16_1_c_0`, `s16_1_g_3`
