---
order: 1340
---
area: `utmp`/`lckpwdf` locks
libniji: Open-file-description locks with timed retries; no `SIGALRM`. They do not exclude programs that take classic `fcntl` locks on the same files.
glibc: Classic locks with an alarm.
decision: D-17.4, D-17.5
clauses: no clause ID (§17.4 `lckpwdf`), `s17_6_g_0`
