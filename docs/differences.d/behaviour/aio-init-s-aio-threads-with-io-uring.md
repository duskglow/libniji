---
order: 2700
---
area: `aio_init`'s `aio_threads` with io_uring
libniji: No effect: requests on different descriptors run concurrently whatever the value (it bounds the worker engine only, which runs when io_uring is refused).
glibc: Bounds how many requests run at once, so a request can wait behind a blocked one on another descriptor.
decision: D-11.8
clauses: `s11_11_c_0`
