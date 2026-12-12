---
section: changes
---
- **Less address space in every process:** the locale record table and the class tables of compiled locales are no
  longer reserved in `libc.so.6`'s and every static program's `.bss` (about 380 KiB less `VmSize`); the class table
  of a compiled locale is made when the locale is loaded, and records past the first 36 are allocated when needed.
