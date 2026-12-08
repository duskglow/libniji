---
section: changes
---
- **Creating threads makes no `prlimit64` or `uname` call:** the default thread stack size is the `RLIMIT_STACK`
  soft limit read once by the start code, before `main`, and the kernel version the thread runtime needs comes from
  the vDSO. A program that installs a seccomp filter after start-up without those calls (chrony's `-F 1`) can create
  threads. A `setrlimit(RLIMIT_STACK)` after start-up no longer changes the default stack size of new threads;
  `pthread_attr_setstacksize` and `pthread_setattr_default_np` change it.
