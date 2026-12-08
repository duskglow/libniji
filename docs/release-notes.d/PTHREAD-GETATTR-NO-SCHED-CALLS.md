---
section: changes
---
- **`pthread_getattr_np` makes no scheduling system call:** it reports a thread's scheduling policy and
  priority from the record libniji keeps per thread, so a program whose seccomp filter forbids
  `sched_getscheduler` and `sched_getparam` can read its threads' attributes. `pthread_getschedparam`
  asks the kernel once per thread and keeps the answer, and the reported policy includes
  `SCHED_RESET_ON_FORK` when it was set (D-22.35).
