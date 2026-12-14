---
section: changes
---
- **Locale files are checked before use:** the locale archive and per-locale category files (including
  those found through `LOCPATH`) must be regular files owned by root, or by the real user in a process that
  is not setuid/setgid, and must not be writable by group or others. A file that fails is treated as absent,
  so `setlocale` returns NULL for a locale only that file provided; a FIFO at such a path is refused by its
  type and never waited for. An archive or category file with a bad magic number, header offsets out of
  range or a bad category image is likewise ignored. Each owner, mode or format refusal is reported once
  per file version to syslog (`LOG_AUTHPRIV|LOG_CRIT`, ident `niji-trust`). The check adds no system call
  for a root-owned file; a file owned by the real user costs one `getuid`, and one owned by the overflow
  user ID adds two `/proc` reads. The alias table (`locale.alias`) and the `iconv` charmaps are not
  checked.
