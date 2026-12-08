---
order: 2930
---
area: `ttyname` without `/proc`, or for a pty of another devpts instance
libniji: `ENODEV` (`/proc` required, OD-5).
glibc: Scans `/dev`; `ENOTTY` for the other instance.
decision: D-19.3
clauses: `s19_3_f_1`
