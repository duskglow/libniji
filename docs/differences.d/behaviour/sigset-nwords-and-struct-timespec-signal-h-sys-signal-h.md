---
order: 3110
---
area: `_SIGSET_NWORDS` and `_STRUCT_TIMESPEC` (`<signal.h>`, `<sys/signal.h>`, `<sched.h>`; C 7.1.3, headers slice 8)
libniji: Not defined: they are names reserved to the implementation, so no program may rely on them, and the size of `sigset_t` comes from the layout table.
glibc: The headers define both for their own use.
decision: D-X.129 (rulings #6443, #6467). No compatibility option: a header has no run-time switch and a conforming program cannot use a reserved name.
clauses: no clause ID
