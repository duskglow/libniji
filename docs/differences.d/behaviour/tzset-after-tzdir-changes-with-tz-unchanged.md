---
order: 3210
---
area: `tzset` after `TZDIR` changes with `TZ` unchanged
libniji: The explicit `tzset` re-reads `TZDIR`; the implicit one does not.
glibc: Neither reads it again (probe `tzdir_probe2.c`, liella-historic:handoff/tz-fresh.md on `fix/tz-fresh`).
decision: owner-accepted 2026-10-09 (note: documents main's `tzset` only once `fix/tz-fresh` has landed)
clauses: `s23_6_g_0`
