---
section: changes
---
- **`LD_DEBUG=trust` shows a refused locale or zone file:** in a process that is not setuid/setgid, a
  locale or time-zone file that is refused (wrong owner, writable by group or others, or not a locale
  file) prints one line on standard error naming the file and the reason, for example
  `(writable by group or others)`. Without `LD_DEBUG=trust` nothing is printed there; the syslog record is
  unchanged.
