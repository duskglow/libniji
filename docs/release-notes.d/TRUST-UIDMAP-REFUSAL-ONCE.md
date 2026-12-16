---
section: changes
---
- **A refused `/proc/self/uid_map` open is made once (D-X.1007, libniji#44):** when a sandbox refuses the open
  (`EACCES` or `EPERM`), later checks of files shown as owned by the overflow user ID make no further open and
  so no further broker log line; such files are still not trusted on that ground. A successful read is still
  made per check.
