* On Linux 6.10 and later, the locale archive and locale category files libniji accepts and keeps mapped are
  sealed with `mseal`: `mprotect`, `munmap` and `mremap` of those ranges then fail with `EPERM`. On an older
  kernel nothing changes except one failed `mseal` call in a process that loads a locale file. Tools that unmap
  or rebuild a process's mappings (checkpoint and restore) meet `EPERM` on these ranges (D-X.286).
