---
order: 2850
---
area: `SIGEV_THREAD` notifications whose attributes name a caller-supplied stack (`pthread_attr_setstack`), due while an earlier one is on it (AIO requests completing together; timers and message queues likewise)
libniji: One at a time: each starts once the previous thread has left the stack.
glibc: Started at once, on the same stack.
decision: D-11.11, D-23.3, D-25.5 (owner, 2026-10-04)
clauses: `s11_11_c_0`, `s23_4_c_3_3`, `s25_3_c_3`
