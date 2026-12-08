---
order: 930
---
area: Re-reading a zone file named by `TZ`
libniji: At an explicit `tzset` when the file's identity changed.
glibc: Never (only `/etc/localtime` is re-read).
decision: D-23.6
clauses: `s23_6_c_2`, `s23_6_g_0`
