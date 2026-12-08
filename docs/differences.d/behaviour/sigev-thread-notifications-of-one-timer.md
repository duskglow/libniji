---
order: 770
---
area: `SIGEV_THREAD` notifications of one timer
libniji: One at a time; expiries meanwhile are counted as the next notification's overrun.
glibc: A thread per expiry, running concurrently; overruns always 0.
decision: D-23.3
clauses: `s23_4_c_3_3`, `s23_4_c_3_4`
