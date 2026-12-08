---
section: changes
---
- **`struct statx` follows the installed kernel headers:** with `_GNU_SOURCE` (and in C++), `<sys/stat.h>` takes
  `struct statx`, `struct statx_timestamp` and the `STATX_*` names from the kernel's `<linux/stat.h>` when that header
  is installed, so a newer linux-libc-dev's members come through (xfsprogs 6.13 builds with Debian's 6.12 headers:
  `stx_atomic_write_unit_min`); without it, `<sys/stat.h>` keeps a definition of its own. In the same way
  `<sys/prctl.h>` takes the kernel's `<linux/prctl.h>` (`struct prctl_mm_map` and the newest `PR_*` operations) and
  `<sys/socket.h>` the kernel's `<asm/socket.h>` (the newest `SO_*` options) where `__USE_MISC` is defined. Including
  the kernel header before or after the libniji header works either way.
