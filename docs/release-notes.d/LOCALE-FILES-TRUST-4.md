---
section: changes
---
- **`LD_DEBUG=trust` shows a refused locale or zone file:** in a process that is not in secure mode
  (`AT_SECURE`: not setuid, setgid or given file capabilities), a locale or time-zone file refused for its
  owner or for being writable by group or others, or a locale file that is malformed (bad magic number or
  offsets), prints one line on standard error naming the file and the reason, for example
  `(writable by group or others)`. A directory, device, empty or oversized file at such a path is ignored
  without a line. Without `LD_DEBUG=trust` nothing is printed there; the syslog record is unchanged.
