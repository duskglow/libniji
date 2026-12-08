---
order: 3280
---
area: A thread exit (`pthread_exit`, acting on cancellation) inside a `glob` call-out (`errfunc`, the `GLOB_ALTDIRFUNC` functions) (§22.1, §22.3)
libniji: Without an unwinder loaded: `glob`'s own frames between the program and its call-out have unwind work that cannot be unwound (an unwind through them aborts), so the exit writes D-22.23's `FATAL: an exiting or cancelled thread has frames to unwind ...` on standard error and aborts (SIGABRT); the thread's cleanup handlers do not run. With `libgcc_s.so.1` loaded the process ends with SIGSEGV, a defect. No compatibility option yet: how such an exit ends (an unwind through `glob`, checked for the locks and memory it holds, or an abort with a message that names the call-out) is decided in its own change, which also fixes the SIGSEGV and adds the option if the abort stays.
glibc: Ends the thread normally: its cleanup handlers run and `pthread_join` returns the exit's value (black-box probe, glibc 2.39: a plain C program whose `gl_opendir` calls `pthread_exit`).
decision: D-22.36
clauses: `s22_1_c_2`, `s22_3_c_4`
