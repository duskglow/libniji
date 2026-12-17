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

## Probe commands and outputs (role tree at next 65e3860bf, `inc=libc-include`, `cr=$(clang-19 -print-resource-dir)/include`)
Test file: `#include <limits.h>` + `#include <stdbool.h>` + `_Static_assert(BOOL_WIDTH == 1, "BOOL_WIDTH");`
+ `int x = CHAR_WIDTH + LONG_WIDTH;`
```
clang-19 [-m32] -std=gnu2x|c2x -Werror -Wall -Wextra -Wmacro-redefined [-Wsystem-headers] -fsyntax-only -nostdinc \
  -isystem $cr {-isystem|-I} $inc -isystem /usr/include/x86_64-linux-gnu -isystem /usr/include -D_GNU_SOURCE t.c
```
- ours on -isystem, no -Wsystem-headers: rc 1 `static assertion failed due to requirement '8 == 1': BOOL_WIDTH`
  (clang's later definition wins). The same for gnu2x/c2x and amd64/-m32.
- ours on -isystem, -Wsystem-headers: rc 1, `'X' macro redefined` at clang's limits.h:75-86 for BOOL, CHAR, SCHAR,
  UCHAR, SHRT, USHRT, INT, UINT, LONG, ULONG, LLONG, ULLONG _WIDTH, with "previous definition" in ours.
- ours on -I: rc 0 in all 8 combinations.
- `gcc -std=c2x|gnu2x -Wall -Wextra -Wsystem-headers -Werror -fsyntax-only -nostdinc -isystem <gcc include>
  -isystem <include-fixed> -isystem $inc ...` with `int b = BOOL_WIDTH, c = CHAR_WIDTH;`: rc 0 for both.
- Stock headers: `clang-19 -std=gnu2x -Wsystem-headers -Werror -fsyntax-only t.c` gives `'BOOL_WIDTH' macro redefined`
  (+12 "previous definition is here"). `-dM -E` prints `#define BOOL_WIDTH __BOOL_WIDTH__` and
  `#define __BOOL_WIDTH__ 8`, which matches ours (`#define BOOL_WIDTH __BOOL_WIDTH__`).

## Decisions in force
None new.

## Open
- Waiting on the coordinator's answer to the challenge. Recommendation: close owe #739 / #12971 as
  not a libniji defect.

## What not to redo
The probe matrix above. The guard already exists, and there's nothing to plant.

## Next step
None unless the coordinator rules otherwise.
