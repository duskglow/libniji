---
order: 1630
---
area: `pidfd_getpid` without `/proc`
libniji: `ENOSYS` for an open descriptor; `EBADF` for one that is not open.
glibc: `EBADF` for both.
decision: D-18.7, D-X.12
clauses: `s18_5_c_4`
