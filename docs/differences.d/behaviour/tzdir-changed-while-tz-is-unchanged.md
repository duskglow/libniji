---
order: 920
---
area: `TZDIR` changed while `TZ` is unchanged
libniji: An implicit `tzset` keeps the current zone (TZ-FRESH: `TZDIR` is read only when `TZ` changed); the explicit `tzset` selects under the new `TZDIR`.
glibc: Neither re-reads: `TZDIR` is read only when a zone file is loaded.
decision: D-23.6 (TZ-FRESH, owner ruling 2026-10-09)
clauses: `s23_6_c_0`
