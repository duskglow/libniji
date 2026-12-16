---
section: changes
---
- **`pthread_getattr_np` works in a sandbox that answers `sched_getaffinity` with `ENOSYS` (D-22.40):** when that
  call is answered `ENOSYS` (a seccomp filter), `pthread_getattr_np` now returns 0
  with the stack, guard and other attributes filled in and the affinity left unset, as on a fresh attribute object.
  A Firefox child process whose sandbox refuses that call no longer stops at start-up.
