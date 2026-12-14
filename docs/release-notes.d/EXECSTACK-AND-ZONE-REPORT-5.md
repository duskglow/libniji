---
section: changes
---
- **A zone file that others can change is no longer read:** a zone file (`/etc/localtime`, `TZ=name`, `TZ=:file`) that
  group or others can write, or that is owned by someone other than root, is ignored. Only a process that is not
  secure admits other owners: the real user and, inside a user namespace, an owner outside the namespace (the file
  shows the overflow user ID). The program then runs in UTC and a `LOG_AUTHPRIV|LOG_CRIT` system-log record names the
  file, once per version. A directory, a device or a file of an impossible size is ignored without a record. An
  execstack allowlist fragment or directory that is ignored now also writes a system-log record naming it.
