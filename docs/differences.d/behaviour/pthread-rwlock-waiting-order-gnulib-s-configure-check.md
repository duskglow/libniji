---
order: 1780
---
area: `pthread_rwlock` waiting order (gnulib's configure check "reasonable pthread_rwlock wait queue handling")
libniji: The check passes: coreutils and findutils keep `pthread_rwlock_init` and `pthread_rwlockattr_init`.
glibc: The check fails (readers that keep arriving can hold off a waiting writer, the HIST note of §22.5), and gnulib replaces both. Taken from configure's result only; LG-0e ran no separate probe.
decision: Recorded by LG-0e (`validation/results/lg0e/`)
clauses: `s22_5_c_2`
