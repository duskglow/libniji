---
section: changes
---
- **Kernel UAPI headers beside libc headers (D-X.263):** `<linux/time.h>` or `<linux/timex.h>` now compiles together
  with `<sched.h>`, `<signal.h>`, `<sys/stat.h>`, `<fcntl.h>`, `<poll.h>`, `<sys/wait.h>` and the other headers that
  define `struct timespec`, in either order, and `<linux/kernel.h>` or `<linux/sysinfo.h>` with `<sys/sysinfo.h>`.
- **Macro spellings (D-X.263):** `IPTOS_*`, `IPOPT_*`, `IFNAMSIZ`, `FASYNC`, `SIGIOT`, `ELFOSABI_LINUX`,
  `PT_GNU_EH_FRAME`, `RUSAGE_THREAD`, `RUSAGE_LWP` and `IPV6_ADD_MEMBERSHIP`/`IPV6_DROP_MEMBERSHIP` now have the
  replacement text programs see with the reference, so a program's own definition of one draws the same redefinition
  warnings; `IPV6_ADD_MEMBERSHIP` and `IPV6_DROP_MEMBERSHIP` keep the kernel's definition after `<linux/in6.h>`.
