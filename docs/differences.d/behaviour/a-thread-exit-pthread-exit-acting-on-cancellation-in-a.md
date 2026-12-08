---
order: 1790
---
area: A thread exit (`pthread_exit`, acting on cancellation) in a program linked with `-static-libgcc` that loads no `libgcc_s.so.1` (§22.1, §22.3)
libniji: When a frame of the exiting thread has unwind work (`-fexceptions` cleanups, C++ destructors or handlers), libniji writes `FATAL: an exiting or cancelled thread has frames to unwind (cleanups, destructors or handlers) and no unwinder can be found; link libgcc_s dynamically (not -static-libgcc) in a program whose threads exit or are cancelled` on standard error, then aborts (SIGABRT). A thread with nothing to unwind (C cleanup buffers only, or nothing) exits normally, its buffers and key destructors run, also when `libgcc_s.so.1` is not installed. Compatibility option COMPAT-38 (registered): the earlier exit that skips the unwind work.
glibc: Ends the process with SIGABRT and no message when such a program's thread exits with unwind work and `libgcc_s.so.1` is installed; when `libgcc_s.so.1` is not installed, every thread exit through `pthread_exit` or cancellation ends with SIGABRT after `libgcc_s.so.1 must be installed for pthread_exit to work`, also with nothing to unwind (black-box probe, glibc 2.39, ruling #7118).
decision: D-22.23
clauses: `s22_1_c_2`, `s22_3_c_4`
