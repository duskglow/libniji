# LIMITS-BOOL-WIDTH-CLANG handoff

Branch `task/limits-bool-width-clang`, based on next at 65e3860bf. No code change: the premise is false
(challenge #13434).

## Findings (black-box probes on the build role, clang-19 and gcc 13.3)
- `libc-include/limits.h` already guards `BOOL_WIDTH` with `#ifndef`, like the other twelve C23 width macros.
- clang-19's resource `<limits.h>` comes first on the include path. It `include_next`s ours, then defines all 13
  C23 width macros itself without checking for an earlier definition (`BOOL_WIDTH` becomes `__BOOL_WIDTH__`, 8).
  So the diagnostic is in clang's header, covers all 13 macros, and shows only with `-Wsystem-headers`. A header
  that is included first can't prevent a later redefinition.
- The same happens with clang-19 and the stock reference headers (BOOL_WIDTH redefined, effective value 8).
- Matrix: clang-19 -std=gnu2x/c2x x amd64/-m32 x ours on -isystem/-I x with/without -Wsystem-headers.
  Ours on -isystem: rc 0 without -Wsystem-headers, 13 redefinitions in clang's header with it.
  Ours on -I: rc 0 in every case.
  gcc -std=c2x/gnu2x -Wall -Wextra -Wsystem-headers -Werror: rc 0. `-Wmacro-redefined` is a clang-only option,
  so the brief's gcc variant would fail on that option alone.
- In the stock combination, the effective C23 `BOOL_WIDTH` under clang-19 is 8 (C23 5.2.4.2.1 requires 1). That
  value comes from the compiler's header, not from libniji. data_model.py already leaves `<limits.h>` out of
  the clang widths unit for this reason.

## Decisions in force
None new.

## Open
- Waiting on the coordinator's answer to the challenge. Recommendation: close owe #739 / #12971 as
  not a libniji defect.

## What not to redo
The probe matrix above. The guard already exists, and there's nothing to plant.

## Next step
None unless the coordinator rules otherwise.
