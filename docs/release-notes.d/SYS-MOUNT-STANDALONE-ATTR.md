---
section: changes
---
- **`<sys/mount.h>` standalone `struct mount_attr` and `enum fsconfig_command` (libniji#47):** `<sys/mount.h>` now
  provides fallback definitions of `enum fsconfig_command` (`FSCONFIG_*`, with self-defining macros) and `struct
  mount_attr` when `MOUNT_ATTR_SIZE_VER0` is not defined by `<linux/mount.h>` (such as when a translation unit defines
  `_LINUX_MOUNT_H` before `#include <sys/mount.h>`, as in `lxc`). When `<linux/mount.h>` runs normally in either
  include order, `<sys/mount.h>` leaves the kernel UAPI definitions untouched.
