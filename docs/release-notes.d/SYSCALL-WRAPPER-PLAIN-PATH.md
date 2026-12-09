---
section: changes
---
- **Plain system-call wrappers (SYSCALL-WRAPPER-PLAIN-PATH, D-22.37):** `read`, `write`, `pread` and `pwrite`
  are the bare system call until the process makes its first cancellation request; `fstat`, `stat`, `lstat`,
  `fstatat` (and their `64` names) and `statx` are always the bare system call. Every argument goes to the
  kernel untested, so a NULL buffer is now the kernel's answer: `read(fd, NULL, n)` on a directory is `EISDIR`,
  `write` and `pwrite` of a NULL buffer to `/dev/null` return the count, `read` and `pread` of it from
  `/dev/null` return 0 and from `/dev/zero` fail with `EFAULT`, as in the reference. Cancellation, `errno` and
  `SA_RESTART` behaviour are unchanged.
