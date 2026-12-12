---
section: changes
---
- **A thread may end inside a `glob` call-out (GLOB-CALLOUT-THREAD-EXIT, D-14.26):** `pthread_exit`, cancellation or a C++ exception in `errfunc` or a `GLOB_ALTDIRFUNC` function now unwinds through `glob`: the thread's cleanup handlers run and `pthread_join` returns its value, and the directory `glob` had open is closed. The process used to abort with a message about a missing unwinder (or SIGSEGV with `libgcc_s.so.1` loaded).
