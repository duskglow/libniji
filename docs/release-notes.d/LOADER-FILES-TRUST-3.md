---
section: changes
---
- **The loader ignores an untrusted `/etc/ld.so.cache` or `/etc/ld.so.preload` and says so:** a file that is not a
  regular file, is writable by group or others, is too large, or is owned by someone other than root, the loader's
  owner, or (outside a secure process) the real user or an unmapped owner is treated as absent, with one report to the
  system log.
