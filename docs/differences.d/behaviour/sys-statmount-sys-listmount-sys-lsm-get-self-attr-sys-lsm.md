---
order: 3135
---
area: `SYS_statmount`, `SYS_listmount`, `SYS_lsm_get_self_attr`, `SYS_lsm_set_self_attr`, `SYS_lsm_list_modules` (`<sys/syscall.h>`; ruling #9187)
libniji: Defined (457 to 461) whenever the kernel headers define the matching `__NR_` name: `SYS_<name>` follows the kernel's `__NR_<name>`.
glibc: Undefined on the 2.39 reference (`#ifdef SYS_statmount` is false with the 6.8 kernel headers, which do define `__NR_statmount`); defined, with the same numbers, on Debian trixie's 2.41.
decision: The kernel's numbers are usable through the standard name. No compat option: a program that tests `#ifdef SYS_<name>` takes its fallback only where the name is absent, and the numbers are the kernel's.
clauses: no clause ID
