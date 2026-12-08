---
order: 2630
---
area: POSIX AIO in a `fork` child
libniji: The child inherits no request (POSIX): its own requests run, and `aio_cancel(fd, NULL)` there reports only its own (`AIO_ALLDONE` with none).
glibc: A child forked while a request is in progress, or within about a second of the last completion, never runs a request of its own; `aio_cancel` reports the parent's requests as its own.
decision: D-11.8 (POSIX `fork`)
clauses: `s11_11_c_0`, `s18_2_c_1_1`
