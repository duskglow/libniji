# HEADERS-SYS-SYSCALL-UNCOND: handoff

Branch task/headers-sys-syscall-uncond (see the report json for the head). Done; handed back COMPLETE.

## What changed
- xtask/src/headers/slices/s09.rs `@@syscalls`: `#ifdef __NR_<n>` / `# define SYS_<n> __NR_<n>` / `#endif`, no
  `#ifndef SYS_<n>`; regenerated libc-include/sys/syscall.h (only file whose content changed).
- NEW spec/tools/header_checks/s09.d/30-sys-redefine.py: problems() compiles a program that defines every SYS_<n>
  as an undeclared name, includes <sys/syscall.h>, asserts each is the kernel number; every accepted ftm config,
  C and C++, `-Wall -Wextra -Werror` without -Wsystem-headers (a program's flags). Run with `--only sys/syscall`.
- records/decisions/D-X/D-X.119.toml (one clause), docs/release-notes.d/HEADERS-SYS-SYSCALL-UNCOND.md, plants file
  handoff/HEADERS-SYS-SYSCALL-UNCOND-plants.txt (3 CAUGHT).

## Evidence (mei, role s1)
- Yohane's probe (`#define SYS_futex 999999` then the include): stock 202, 0 diagnostics; libniji before 999999;
  after 202, 0 diagnostics; gcc and g++, default and -Wall -Wextra.
- Through `-I` instead of `-isystem` (not a system header) gcc warns "SYS_futex redefined". Installed headers and
  niji-gcc/niji-g++ (tools/deb/niji-gcc: -isystem) are system headers. tools/probe/probe uses `-I <tree>/include`
  (test tool only).
- Stock comparison, own black-box probe (no header text read): 40 ftm configs x {plain, every name predefined,
  <syscall.h>} x {default, -Wall -Wextra}: before 14352 differing lines; after 0 DIFF except 585 lines for five
  names stock 2.39 does not define (statmount, listmount, lsm_get_self_attr, lsm_set_self_attr, lsm_list_modules),
  pre-existing, flagged #9186 (info).
- boost 1.83 (Debian source from the local mirror via pkgsrc_root.sh) fiber/detail/futex.hpp after <atomic>,
  <cstdint>, calling futex_wake: stock rc 0, before rc 1 (`SYS_futex_time64` not declared), after rc 0, 0 diags.
- Jobs: headers-sys-syscall-uncond-gate1 (rc 0, FULL: the train's), -plants1 (3/3 CAUGHT), -hcheck1 (0 failed of
  28789). Probe scripts: mei:~/work/headers-sys-syscall-uncond/.

## Open
- #9186: SYS_ names beyond stock's set (5 names): keep (recommend) + differences row, or trim. Not in this story.
