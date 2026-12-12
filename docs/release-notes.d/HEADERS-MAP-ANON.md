---
section: changes
---
- **`MAP_ANONYMOUS` and `MAP_ANON` keep their value whatever the program defined first:** a program that defines
  `MAP_ANONYMOUS` as `MAP_ANON` (or the reverse) before `<sys/mman.h>` (mesa's rtasm_execmem.c) finds both at the flag
  value after the header, as with the reference; `MAP_ANONYMOUS` is spelled `0x20`, as in the kernel's header.
