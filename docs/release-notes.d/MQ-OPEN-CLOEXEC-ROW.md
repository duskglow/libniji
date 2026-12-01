---
section: changes
---
- **`mq_open` passes the caller's flags to the kernel as given:** it no longer adds `O_CLOEXEC` to the system
  call, so a system-call trace shows the same `mq_open` line as under glibc. The descriptor is still close-on-exec,
  because Linux makes every message queue descriptor close-on-exec (mq_overview(7)).
