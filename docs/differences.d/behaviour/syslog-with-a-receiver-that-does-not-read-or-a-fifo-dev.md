---
order: 2320
---
area: `syslog` with a receiver that does not read, or a FIFO `/dev/console` without a reader
libniji: Waits at most one second for room, then the message counts as not delivered (`LOG_CONS`: the console, opened without blocking).
glibc: Blocks the caller indefinitely (in `send`, or in `open` of the console).
decision: D-26.1 (never block forever)
clauses: `s26_1_c_1_1`, `s26_1_g_2`, `s26_1_g_3`
