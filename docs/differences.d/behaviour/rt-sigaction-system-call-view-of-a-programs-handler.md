---
order: 651
---
area: the kernel's view of a handler installed with `sigaction` (`syscall(SYS_rt_sigaction)`, read directly)
libniji: The kernel holds the library's handler entry, which counts the handler on the thread and then jumps to the program's handler with the kernel's arguments and return address (no extra frame; the restorer is unchanged). `sigaction`, `signal` and the other library routes report the program's handler.
glibc: The kernel holds the program's handler.
decision: D-11.13 (gain: correctness, `aio_suspend` fails with `EINTR` for every handler that runs during it, as POSIX requires, under load too; compat flag: none, since restoring the direct install brings back the lost `EINTR`, and the library's routes already report the program's handler)
clauses: `s11_11_c_0`
