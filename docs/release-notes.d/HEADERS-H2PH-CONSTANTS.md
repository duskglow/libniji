---
section: changes
---
- **perl's h2ph sees the enumeration constants of the installed headers (HEADERS-H2PH-CONSTANTS, D-X.223):** the .ph
  files h2ph writes now define the constants libniji's headers declare as members of an enumeration without a name,
  with the values C sees: `MSG_PEEK`, `SHUT_RDWR` and `SCM_RIGHTS` in `sys/socket.ph`, the `si_code` values,
  `REG_*`, `SIGEV_*`, `SS_*` in `wait.ph`, `_SC_*` and `_NL_*` among others, so a Perl program that requires
  `sys/socket.ph` and uses `MSG_PEEK` runs. C and C++ programs see the same declarations, types and macros as before.
  The h2ph header check now also compares, for every header, each integer constant a C program has with the .ph
  file's value. Known limitation: h2ph translates a character constant with an escape (`'\0'`) as the backslash's
  code, so `_POSIX_VDISABLE`, `CEOL`, `CBRK`, `CSTATUS`, `AREGTYPE` and `REC_ESC`/`REC_EOR`/`REC_EOF` have a wrong
  value in the .ph files; those constants keep the type `char` in C++.
