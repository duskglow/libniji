---
section: changes
---
- **`<sys/syscall.h>` replaces a program's own earlier `SYS_<name>` (D-X.119):** each `SYS_<name>` is the kernel's
  `__NR_<name>` whenever the kernel header defines it, even when the program defined `SYS_<name>` before the include;
  the redefinition is silent in the installed (system) header. Programs that define a fallback first and include the
  header after, such as boost 1.83's fibers (`SYS_futex`), now get the kernel's number and compile.
