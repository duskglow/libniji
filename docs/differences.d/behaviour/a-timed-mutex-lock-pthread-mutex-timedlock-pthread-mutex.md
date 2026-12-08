---
order: 1800
---
area: A timed mutex lock (`pthread_mutex_timedlock`, `pthread_mutex_clocklock`, `mtx_timedlock`) on a held mutex, or a timed join (`pthread_timedjoin_np`, `pthread_clockjoin_np`) of a running thread, with an invalid tv_nsec beside a negative tv_sec (§22.1, §22.4)
libniji: EINVAL (`thrd_error`): a call that would block checks tv_nsec first, whatever tv_sec (POSIX: these functions "shall fail" with EINVAL for such a tv_nsec when the call would block). A free mutex or an ended thread is taken without a look at the deadline, as in glibc. Compatibility option COMPAT-42 (registered).
glibc: ETIMEDOUT (`thrd_timedout`) for the plain mutex kinds, `mtx_timedlock` and the joins: the past deadline is decided first (black-box probe, glibc 2.39).
decision: D-22.26
clauses: `s22_4_c_5`
