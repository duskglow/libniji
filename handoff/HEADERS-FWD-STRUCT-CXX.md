# HEADERS-FWD-STRUCT-CXX handoff

Branch `task/headers-fwd-struct-cxx` (from next 947cb5e1b). Role: shiki:~/w/sh3.

## What landed on the branch
- Every forward-only tag declaration (`struct X;` / `union X;` written so a prototype or member can name X) is
  under `#ifndef __cplusplus`. Generator: one helper `c_only_tags` (xtask/src/headers/emit.rs) used by the three
  emission paths (functions.rs `emit_needs`, types.rs `type_words` x2, typedefs.rs `FILE`/`__FILE` typedef). Templates
  with their own forward declarations: glob.h.in, pthread.h.in, sgtty.h.in, proc_service.h.in, thread_db.h.in.
- libc-include/ regenerated (`cargo xtask headers-gen` on the role, copied back with lab_copy.sh): 80 headers,
  +1007/-4 lines, pure additions of the guards. C text unchanged. Bare tag lines reachable in C++: 528 before, 0 after.
- Check fragment spec/tools/header_checks/s05.d/40-cxx-forward-tags.py: `problems` scans every generated header
  (allowed: C-only, or a header's own incomplete type under its `__NIJI_D_<kind>_X` guard); units: the owner's
  libniji#38 probe in every C++ config, namespace pairs for timespec, tm, iovec, timeval, termios, stat, FILE in
  cxx98 and cxx23. C prototype scope stays covered by P5 (-Wall -Wextra -Werror in every C config).
- Decision D-X.289 (reserved via ops), release note docs/release-notes.d/HEADERS-FWD-STRUCT-CXX.md.

## Decisions in force
- C++ gets no forward declaration at all, rather than the brief's `__NIJI_D_struct_X` guard: an elaborated type
  specifier already finds a visible ::X and otherwise declares X in the enclosing namespace, while a macro guard
  still hides a ::X declared without the macro (program, UAPI header, another forward declaration). D-X.289.
- `struct sigaction` has no namespace-pair unit: <signal.h> is its only declarer and its include guard stops a
  second inclusion in a namespace; the static scan covers it.

## Open / not to redo
- The direct-tier gate runs the xtask set + headers-gen-check only (header_check.py is the train's FULL step); a full
  `python3 spec/tools/header_check.py` ran as its own job on the final head (see report jobs).
- Plants: 5 in handoff/HEADERS-FWD-STRUCT-CXX.plants; run 1 had 3 WARN-NO-MSG from `\d` in grep -E patterns
  (fixed; rerun is plants2).

## Next step
None if the jobs named in the report are green; the train's FULL gate decides.
