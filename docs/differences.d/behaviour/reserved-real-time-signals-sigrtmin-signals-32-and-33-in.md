---
order: 850
---
area: Reserved real-time signals (`SIGRTMIN`; signals 32 and 33 in masks)
libniji: One reserved signal, 32 (cancellation and the credential broadcast share it): no caller's set blocks it and no reported set (`sigprocmask`'s and `pthread_sigmask`'s old set included) shows it. `SIGRTMIN` is 33, and 33 is an ordinary signal: a set blocks, unblocks and installs it like any other. No compatibility option: the reservation is fixed for the whole process from start-up (owner ruling OD-8, 2026-10-04); a program that names real-time signals as `SIGRTMIN + n` gets the right numbers either way. The handler for 32 is installed by the first thread creation (owner ruling #7075, 2026-11-20): a raw 32 sent to the process before its first thread ends it.
glibc: Two reserved signals, 32 and 33; `SIGRTMIN` is 34. The mask calls leave 32 and 33 out of a caller's set, and a reported old set shows them when the thread has them blocked.
decision: D-20.1
clauses: `s20_1_c_2`, `s20_3_c_1`
