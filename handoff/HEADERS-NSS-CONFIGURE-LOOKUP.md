# HEADERS-NSS-CONFIGURE-LOOKUP handoff

Branch task/headers-nss-configure-lookup, from origin/next 3c03c210b. Status: complete.

## What changed
- `headers/reserved.tsv`: `__nss_configure_lookup emit` (R-H7). headers-gen leaves `__x` names out unless that table
  says emit; spec/abi already had the prototype, visibility (all configs but time64only) and noexcept rows.
- `libc-include/nss.h` regenerated: `extern int __nss_configure_lookup (const char *, const char *) __NIJI_NOTHROW;`.
- Test: the GAPS-P `<nss.h>` unit (spec/tools/header_checks/s13.d/b0-stage2-gaps-p.py) calls the function and takes
  its address as `int (*)(const char *, const char *)` in every C and C++ configuration (39 units).
- Release note fragment docs/release-notes.d/HEADERS-NSS-CONFIGURE-LOOKUP.md.

## Evidence (mei)
- Black-box probe (scratch probe.sh, compile only): stock declares it in C89..C2x, strict ISO, POSIX/XOPEN, GNU,
  default, fortify, time64, C++98..C++23; signature int (const char *, const char *); C++ noexcept; nothrow+leaf in C;
  no nonnull, warn_unused_result, pure, const, deprecated, access, malloc. next: call fails in every config. Branch:
  equal to stock in every row except C nothrow/leaf (`__NIJI_NOTHROW` is empty in C for every declaration; header-wide,
  not this story).
- rpcbind src/rpcbind.c:190 reduced (-DHAVE_NSS_H=1 -Werror=implicit-function-declaration): next red, branch green,
  stock green.
- validation/headers_p4.py --no-cxx: next 1389 differences, branch 1386; the 3 removed are the nss.h
  __nss_configure_lookup callsites rows; none added. The 1386 are there on next too (host-level, not this change).
- Plants 3/3 CAUGHT (handoff/HEADERS-NSS-CONFIGURE-LOOKUP-plants.txt); direct gate rc 0, escalated
  `FULL: the train's` (generated header inputs).

## Open
- C-level nothrow/leaf on all generated declarations: open for a separate story if wanted (codegen only).
- Exported functions with no prototype in general: HEADERS-EXPORTED-PROTOTYPES-SWEEP (not started here).

## Next step
None for this story: the CI train runs FULL.
