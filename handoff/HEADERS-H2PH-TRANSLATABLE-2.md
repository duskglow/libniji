# HEADERS-H2PH-TRANSLATABLE-2 (libniji#31): continuation of HEADERS-H2PH-TRANSLATABLE

Branch `task/headers-h2ph-translatable-2` (same history as `task/headers-h2ph-translatable`), role keke:~/w/n2.
Decision D-X.217 (records/decisions/D-X/D-X.217.toml). The code change and its checks are unchanged from
HEADERS-H2PH-TRANSLATABLE (handoff/HEADERS-H2PH-TRANSLATABLE.md: decisions, rejected options, proofs).

## Why the last run went red
- handback-check ran on e0e867ef8, which still edited the train-owned plan/07-decisions view. 5898e5048 and 77c963906
  (already on the branch) restore it and write the D-X.217 record; this run's head carries them. Inherited head:
  `cargo xtask static` and `cargo xtask clippy` clean (only the existing MSRV-config warning).

## Gap closed: Debian's own h2ph and Debian's own check
- Source from the local mirror (pkgsrc_root.sh perl): trixie perl 5.40.1-6+deb13u1. Its /usr/bin/h2ph is the same as
  the one built from the source's utils/h2ph.PL.
- debian/rules header step: `cd /usr/include; h2ph -a -d LIB $(cat debian/headers)` (9 headers: asm/termios.h
  syscall.h syslimits.h syslog.h sys/ioctl.h sys/socket.h sys/time.h wait.h sysexits.h; h2ph errors ignored), then
  debian/fixheaders, then `debian/check-require` (a `require` with @INC limited to the build tree) on each .ph;
  one failure stops the build.
- Replayed on keke under `unshare -r -m` with a tree bind-mounted over /usr/include (the host's /usr/include minus
  libc6-dev's files, plus the libniji tree under test; perl-base copied into the build tree for check-require):
  host glibc 9/9 pass; next 762175bc6 8/9 (sys/socket.ph: syntax error at the `__has_include (<asm/socket.h>)` line);
  this branch 9/9. The premise holds; __has_include is the cause.
- header_checks/h2ph.py with `NIJI_H2PH=<Debian h2ph>`: next 4 of 246 fail (prctl, rseq, socket, stat), branch 0 of
  246; the native include/ tree 0 of 1.

## Finding beyond this story (flag #10259, INFORMATIONAL)
- Black-box value dump (require each of the 9 .ph files, call every constant sub): the branch's files lack 112
  constants the host glibc's define: sys/socket.ph 25 (MSG_*, SHUT_RD/WR/RDWR, SCM_RIGHTS), wait.ph 87 (BUS_/CLD_/
  FPE_/ILL_/POLL_/SEGV_/SI_/TRAP_ si_code values, REG_*, SIGEV_*, SS_*, P_ALL). The other 7 headers: none missing,
  no value differs (apart from function-like macros called without arguments). All 112 are enumerators in libniji's
  headers (an enum whose members each sit under `#ifndef X`, then `#define X X`); h2ph writes no sub for them.
  Debian's check passes regardless (it only requires). Recorded as a known limitation in the release note.
- Recommended follow-up: a story for h2ph value parity of enum constants (decide on merit how a header can give
  h2ph a value without changing what C/C++ see; extend h2ph.py to compare values).

## Not done / next
- Exact next step: none for this story. Follow-up above if the coordinator opens it.
