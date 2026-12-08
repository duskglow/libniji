---
order: 2640
---
area: `close` (and `close_range`, `closefrom`, `dup2`, `dup3`) of a descriptor with AIO requests queued
libniji: The requests that have not started are cancelled (`ECANCELED`, notified); a started one completes as if the descriptor were open.
glibc: A queued request runs after the close, on the closed descriptor (`EBADF`), or on whatever file the number names by then.
decision: D-11.8 (POSIX `close`: "may be canceled")
clauses: `s11_11_c_0`
