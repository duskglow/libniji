---
order: 3105
---
area: `SYS_uretprobe` and `SYS_mseal` (`<sys/syscall.h>`, headers slice 9; ruling #9187)
libniji: Defined (335 and 462) whenever the kernel headers define the matching `__NR_` name: `SYS_<name>` follows the kernel's `__NR_<name>`, and `spec/tools/header_checks/s09.d/40-kernel-names.py` fails when the kernel headers name a system call that `<sys/syscall.h>` does not. With the 6.8 kernel headers of the reference system neither is defined, as on the reference.
glibc: Undefined on the 2.39 reference also with Linux 6.12 kernel headers, which define `__NR_uretprobe` and `__NR_mseal` (probed by compiling); defined, with the same numbers, on Debian trixie's 2.41.
decision: The kernel's numbers are usable through the standard name with any kernel headers. No compat option: a program that tests `#ifdef SYS_<name>` takes its fallback only where the name is absent, and the numbers are the kernel's.
clauses: no clause ID
