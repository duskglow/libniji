---
order: 1620
---
area: `ttyname` without `/proc`
libniji: The name the device number gives (`/dev/pts/N`, `/dev/ttyN`, `/dev/ttySN`, `/dev/tty`, `/dev/console`, `/dev/ptmx`) when that node is the same terminal, else `ENODEV`.
glibc: Scans `/dev`.
decision: D-19.3, D-X.12
clauses: `s19_3_c_0`, `s19_3_f_2`
