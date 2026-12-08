---
order: 3120
---
area: `siginfo_t` and `union sigval` in `<signal.h>` and `<sys/signal.h>` (and so in `<sys/param.h>`, `<resolv.h>` and `<arpa/nameser.h>`, which include `<signal.h>`) under `_POSIX_C_SOURCE` 1 and 2 and `_XOPEN_SOURCE` without the extended set; `__sigsetjmp` in `<pthread.h>` (C 7.1, headers slice 8)
libniji: Visible there: `struct sigaction` is one structure in every configuration and its `sa_sigaction` member needs the two types; the cleanup macros of `<pthread.h>` expand to a call of `__sigsetjmp`.
glibc: Hidden in those configurations (`__sigsetjmp` is declared by `<setjmp.h>`).
decision: D-X.129. No compatibility option: a header has no run-time switch, and a program that defines its own `siginfo_t` under those two levels is the only one that can tell.
clauses: no clause ID
