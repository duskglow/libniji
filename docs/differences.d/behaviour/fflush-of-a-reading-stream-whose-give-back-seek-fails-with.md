---
order: 1760
---
area: `fflush` of a reading stream whose give-back seek fails with an `errno` other than `ESPIPE` (§12.4)
libniji: `EOF` with the seek's `errno`, and the stream's error indicator is set, as POSIX `fflush` says. `ESPIPE` means the stream cannot seek: `fflush` returns 0.
glibc: `EOF` with the seek's `errno`; the error indicator stays clear.
decision: D-12.34 (POSIX `fflush`; ruling #7287). Compatibility option COMPAT-40 (registered).
clauses: `s12_4_f_0`, `cookie_flush_of_read_ahead_reports_the_seek_hooks_errno`
