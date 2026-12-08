---
section: changes
---
- **Headers:** `<nss.h>` declares `int __nss_configure_lookup (const char *, const char *)`, which `libc.so.6`
  already exported, so programs that call it (rpcbind built with `HAVE_NSS_H`) compile without an implicit
  declaration.
