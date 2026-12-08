---
order: 1810
---
area: Locking a `PTHREAD_PRIO_PROTECT` mutex from an unprivileged `SCHED_OTHER` thread (§22.4)
libniji: Every lock form takes a free mutex on the first attempt: POSIX's one EINVAL case (the caller's priority is above the ceiling) cannot hold for a priority of 0. No compatibility option (D-22.27: a refusal that a retry undoes gives a program nothing to rely on).
glibc: A thread's first lock of such a mutex fails with EINVAL and the next attempt takes it (black-box probe, glibc 2.39, ceiling 1, `RLIMIT_RTPRIO` 0).
decision: D-22.27
clauses: `s22_4_c_5`
