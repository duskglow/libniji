---
section: changes
---
- **Kernel header copies (D-X.117):** `<sys/stat.h>`, `<sys/rseq.h>` and `<netinet/in.h>` no longer redefine
  `struct statx`, the rseq structures and enumerations, or `struct in6_addr` and its companions after a copy of the
  kernel's `<linux/stat.h>`, `<linux/rseq.h>` or `<linux/in6.h>` that uses another include guard, such as the kernel
  source tree's `tools/include/uapi`, which libbpf, bpftool and perf put on the include path. `<sys/stat.h>` now
  checks for `STATX_TYPE`, `<sys/rseq.h>` uses the result of its own `__has_include` include, and `<netinet/in.h>`
  checks for `s6_addr`. A kernel `<linux/stat.h>` without `struct statx` (before Linux 4.11) now gets libniji's
  definition.
