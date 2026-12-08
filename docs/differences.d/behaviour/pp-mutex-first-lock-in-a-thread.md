---
order: 3270
---
area: `pthread_mutex_lock`, `pthread_mutex_trylock`, `pthread_mutex_timedlock` of a priority-protected (`PTHREAD_PRIO_PROTECT`) mutex, the first in a thread, by a thread whose priority is not above the ceiling (§22.4)
libniji: Succeeds, as every later lock does: `EINVAL` only when the caller's priority is above the mutex's ceiling (POSIX). Gain: a correct program's first lock in each thread does not fail. No compatibility option: a failure that occurs once per thread is not a behaviour a program can rely on (ruling requested, D-22.34)
glibc: The first such lock in each thread returns `EINVAL` and leaves the mutex unlocked; later locks in that thread succeed (probed on 2.39 with a `SCHED_OTHER` caller)
decision: D-22.34
clauses: `s22_4_c_2`
