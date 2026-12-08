---
order: 2420
---
area: `shm_open`/`shm_unlink` of `.` or `..` (with or without slashes)
libniji: `EINVAL` / `ENOENT`: no object has such a name.
glibc: Open `/dev/shm` itself and `/dev` (`EEXIST` with `O_CREAT\|O_EXCL`; `EISDIR` on unlink).
decision: D-25.2
clauses: `s25_4_c_0`
