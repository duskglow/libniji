---
section: changes
---
* On Linux 6.10 and later, the locale archive and locale category files libniji accepts and keeps mapped are
  sealed with `mseal`: `mprotect`, `munmap` and `mremap` of those ranges then fail with `EPERM`. Under a seccomp
  filter (a systemd unit's `SystemCallFilter=`, a sandbox) nothing is sealed, reported once per process as a
  `niji-trust` record (`not sealed`; under the filter only the `LD_DEBUG=trust` line). On an older kernel nothing changes except a seccomp check and one failed `mseal`
  call in a process that loads a locale file. Tools that unmap
  or rebuild a process's mappings (checkpoint and restore) meet `EPERM` on these ranges (D-X.286).
