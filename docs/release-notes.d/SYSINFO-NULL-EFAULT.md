---
section: changes
---
- **`sysinfo` passes the caller's pointer to the kernel:** `sysinfo(NULL)` now makes the system call with NULL and
  returns the kernel's -1 with `errno` `EFAULT`, so a tracer such as strace sees `sysinfo(NULL) = -1 EFAULT` (the
  caller's result was already -1 with `EFAULT`); a given structure is filled by the kernel directly.
