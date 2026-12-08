---
order: 2910
---
area: Re-reading a zone file named by `TZ` (§23.6)
libniji: When the file's identity (device, inode, size, modification and change times) changed: at once at an explicit `tzset` or a changed `TZ`/`TZDIR`, and by an implicit `tzset` (`localtime`, `mktime`, `ctime`) at most once per second.
glibc: Never, not even at an explicit `tzset` with the same `TZ` (probed 2026-10-05: a file replaced by rename).
decision: D-23.6 (owner ruling 2026-10-05)
clauses: `s23_6_c_0`, `s23_6_g_0`
