---
order: 790
---
area: Diagnostics on standard error (`NIJI_DIAG=<topic>[,...]`, `all`; topic `timers`)
libniji: Opt-in: with a topic named in the environment (read once, lazily, when the first reportable event happens, not at start; ignored under `AT_SECURE`), rare events of that topic are reported as one line on descriptor 2 (`<program>: niji: <topic>: <text>`, one `write`), once when a failure episode begins and once when it ends; `timers`: a `SIGEV_THREAD` notification thread that cannot be created and is retried (D-23.3). Unset (the default), nothing is written, startup is unchanged and no common path does any work. Gain: diagnosability (owner ruling #422): a process starved of threads or memory says so instead of failing silently.
glibc: No such variable; nothing is reported (the expiry is dropped silently, row above).
decision: D-2.9 (owner ruling #422)
clauses: `s23_4_c_3_3`
