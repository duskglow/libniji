# HEADERS-H2PH-CONSTANTS: perl's h2ph sees every constant a C program sees

Branch `task/headers-h2ph-constants` (stacked on `task/headers-h2ph-translatable-2`, not on next yet), role shiki:~/w/sh3.
Decision D-X.223; differences row docs/differences.d/behaviour/h2ph-si-user-si-queue.md (no compat option, reason in it).

## Premise check (this branch's base, black-box value dump, Debian's 9 headers vs the host reference's .ph files)
- Public constants missing: sys/socket.ph 25, wait.ph 87 (112), as the brief said. After: 0 and 0.

## Decision in force
- Cause: each member of an enumeration without a name is under its own `#ifndef NAME`; h2ph strips `#if` blocks inside
  an enum body and skips `#define X X`. Named and typedef'd enums (unguarded bodies) were already read by h2ph.
- Fix (xtask/src/headers/enums.rs `anon_body`): after the enum, the members as `#define NAME VALUE` inside
  `#ifndef __LINE__` (C/C++ always define __LINE__; h2ph's _h2ph_pre.ph does not), narrow member conditions kept.
- Rejected: a fallback `#ifndef X/#define X v` after each `#define X X` (tried first: missed `_NL_*`, `mtx_*`, `_IS*`,
  which have no self macro); unguarded members; value macros (C++ type, `#if` value change).
- Proof C/C++ unchanged: `-E -dD -P` of all 246 headers, gcc x5 configurations + g++ x2, with and without kernel
  headers: 3444 pairs, 0 differ (scratch script, not in the tree).

## Check added (spec/tools/header_checks/h2ph.py `values`)
- Per header: `gcc -E -dD` names defined in the tree (no `__` prefix) + enum members; a `-S` probe classifies integer
  constants and gives values (no link); perl requires the .ph and calls each sub. C config = h2ph's `_h2ph_pre.ph`
  (std + feature macros: _GNU_SOURCE, _FILE_OFFSET_BITS=64, _FORTIFY_SOURCE=3 ...), no kernel headers.
- Before: 5161 of 33041 differ (216 headers; 30 need kernel headers, skipped). After: 0. ~6 s on shiki.
- Escaped char constants (`'\0'`: _POSIX_VDISABLE, CEOL, CBRK, CSTATUS, AREGTYPE, REC_*) are an h2ph limit: NOTE,
  not FAIL (C++ type `char`). Plants: 2/2 caught.

## Open / next
- Reference .ph dumps also differ for NL_MSGMAX/NL_NMAX/NL_SETMAX/NL_TEXTMAX/SSIZE_MAX/NFDBITS/FP_XSTATE_MAGIC2_SIZE
  (reference .ph gives no value; libniji's give the C value): informational, no row.
- Exact next step: none for this story.
