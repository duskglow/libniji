---
section: changes
---
- **Kernel UAPI headers beside libc headers (D-X.263):** `<linux/time.h>` or `<linux/timex.h>` now compiles together
  with `<sched.h>`, `<signal.h>`, `<sys/stat.h>`, `<fcntl.h>`, `<poll.h>`, `<sys/wait.h>` and the other headers that
  define `struct timespec`, in either order, and `<linux/kernel.h>` or `<linux/sysinfo.h>` with `<sys/sysinfo.h>`.
