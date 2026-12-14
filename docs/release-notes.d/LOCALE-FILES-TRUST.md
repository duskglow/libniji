---
section: changes
---
- **Locale files are checked before use:** the locale archive and per-locale category files (including
  those found through `LOCPATH`) must be owned by root, or by the real user in a process that is not
  setuid/setgid, and must not be writable by group or others. A file that fails is treated as absent, so
  `setlocale` returns NULL for a locale only that file provided. An archive or category file with a bad
  magic number, header offsets out of range or a bad category image is likewise ignored. Each refusal is
  reported once per process version to syslog (`LOG_AUTHPRIV|LOG_CRIT`, ident `niji-trust`). No added system
  call.
