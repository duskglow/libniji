---
section: changes
---
- **`L_SET`, `L_INCR`, `L_XTND` (D-X.201):** `<unistd.h>` and `<sys/file.h>` (and `<signal.h>`) can be included
  together in either order with `-Wsystem-headers -Werror`, C and C++: the first header included defines the three
  names, a later one none of them.
- **`<sys/syscall.h>` (ruling #9187):** `SYS_<name>` is defined for every system call the kernel headers name with
  `__NR_<name>`, including `SYS_uretprobe` (335) and `SYS_mseal` (462) with Linux 6.12 kernel headers; a header check
  fails when the kernel headers name a system call `<sys/syscall.h>` does not.
