---
order: 780
---
area: `SIGEV_THREAD` timer expiry whose notification thread cannot be created (thread limit, memory)
libniji: Retried with a back-off doubling from 10 ms to at most 1 s until a thread starts (the overrun counts the expirations meanwhile) or the timer is deleted; `timer_settime` drops the pending retry. Each failure episode is noted once at its start and once at its recovery (a counter in `selftest` builds; a line on standard error with `NIJI_DIAG=timers`, D-2.9). Compat flag: placeholder, none yet (owner policy).
glibc: The expiry is dropped silently: a one-shot is never notified, and a periodic timer's lost expirations are not counted in any later overrun (probe, Zen 1, 2026-10-21).
decision: D-23.3 (owner ruling #269)
clauses: `s23_4_c_3_3`, `s23_4_c_3`
