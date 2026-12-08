---
order: 2160
---
area: `nftw`'s `nopenfd`; walks deeper than `PATH_MAX`
libniji: Accepted and ignored: one descriptor is held per directory level (closed and reopened when the process runs out), so any depth is walked with any `nopenfd`, `FTW_CHDIR` included.
glibc: Bounds the open descriptors; with `nopenfd` 1 a tree whose paths outgrow `PATH_MAX` fails with `ENAMETOOLONG`.
decision: D-13.4
clauses: `s13_3_c_2`, `s13_3_i_0`
