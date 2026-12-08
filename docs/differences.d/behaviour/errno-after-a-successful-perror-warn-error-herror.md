---
order: 370
---
area: `errno` after a successful `perror`, `warn`, `error`, `herror`
libniji: The caller's value, unchanged: an error report does not disturb the `errno` the caller still has to look at (compat flag COMPAT-15).
glibc: Sometimes `EINVAL` after `perror`, depending on stream state.
decision: D-2.2, D-2.3
clauses: `s2_2_c_6`, `s2_3_c_0`, `s0_6_c0_1_2`, `psignal_stderr_stream_cases`
