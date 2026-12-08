---
section: changes
---
- **Creating threads makes no `prlimit64` call:** the default thread stack size is the `RLIMIT_STACK` soft limit read
  once by the start code, before `main`. A program that installs a seccomp filter after start-up without the rlimit
  calls (chrony's `-F 1`) can create threads. A `setrlimit(RLIMIT_STACK)` after start-up no longer changes the
  default stack size of new threads; `pthread_attr_setstacksize` and `pthread_setattr_default_np` change it.
