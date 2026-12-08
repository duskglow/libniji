---
section: changes
---
- **`__always_inline` and the rest of the `<sys/cdefs.h>` declaration vocabulary; `<bits/wordsize.h>` and
  `<bits/poll.h>` installed:** `<sys/cdefs.h>` (and every header that includes it, such as `<stdio.h>` and
  `<stdlib.h>`) defines `__always_inline`, `__attribute_const__`, `__attribute_noinline__`, `__extern_inline`,
  `__flexarr`, `__glibc_has_attribute`, `__bos` and the other declaration helpers glibc 2.39's defines, in the same
  feature-macro configurations, so btrfs-progs 6.14 (whose kernel-derived lists and trees use `static
  __always_inline`) compiles. `<bits/wordsize.h>` gives `__WORDSIZE` on its own. `<bits/poll.h>` exists, so
  rpcbind 1.2.7's `src/rpcb_svc_com.c`, which includes it after `<poll.h>`, compiles; as with glibc 2.39, the
  `POLL*` constants come from `<poll.h>` or `<sys/poll.h>`, and `<bits/poll.h>` included before either is an error
  (D-X.189).
