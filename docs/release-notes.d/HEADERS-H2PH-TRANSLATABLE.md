---
section: changes
---
- **perl's h2ph translates every installed header (HEADERS-H2PH-TRANSLATABLE, D-X.217, libniji#31):**
  `<sys/socket.h>`, `<sys/stat.h>`, `<sys/prctl.h>` and `<sys/rseq.h>` test for their kernel UAPI header with
  `__has_include ("...")`, a form h2ph turns into Perl, so `h2ph` over the installed headers writes .ph files that
  all compile (Debian's perl build checks this). C and C++ programs see the same declarations as before, with and
  without the kernel headers installed. Only a kernel header that an `-iquote` directory also holds is handled
  differently, now as in the reference: `<sys/stat.h>` takes the `-iquote` `linux/stat.h`, and the other three stop
  with the kernel header's "No such file" when only the `-iquote` directory has it. A new header check runs h2ph over
  the whole tree and `perl -c` on every result. Known limitation: h2ph does not translate enumerators, so the .ph
  files do not define the constants libniji's headers declare that way (`MSG_PEEK`, `SHUT_RDWR` and `SCM_RIGHTS` in
  `sys/socket.ph`; the `si_code` values, `REG_*`, `SIGEV_*`, `SS_*` and `P_ALL` in `wait.ph`); Perl's `Socket` module
  provides the socket ones.
