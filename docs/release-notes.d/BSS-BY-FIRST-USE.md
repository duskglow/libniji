---
section: changes
---
- **Less address space in every process:** the locale record table no longer reserves 112 KiB in `libc.so.6`'s and
  every static program's `.bss`: its first 36 records take one page, and records past them are allocated when needed.
