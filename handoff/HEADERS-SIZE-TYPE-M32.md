# HEADERS-SIZE-TYPE-M32 handoff

Branch `task/headers-size-type-m32`; code commits 9fbac9ab7, 4ad775656 (check by guard), 15d54f65a (scalar_typedef split for code health); the head is the report commit after them.

## What landed on the branch
- `xtask/src/headers/typedefs.rs`: `compiler_type(name)` maps a typedef to its compiler macro; `scalar_typedef` writes the rows it maps
  as `#  ifdef __X_TYPE__` / `typedef __X_TYPE__ name;` / `#  else` / the typedefs.tsv spelling. Covered:
  size_t, ssize_t and __ssize_t (via `__PTRDIFF_TYPE__`), wint_t, [u]int{8,16,32,64}_t, [u]int_least*_t, intptr_t,
  uintptr_t, intmax_t, uintmax_t, their `__` twins, __quad_t and __u_quad_t. size_t, ptrdiff_t and wchar_t in the
  fixincludes headers still come from the compiler's `<stddef.h>`, as before.
- libc-include/ regenerated: 62 files, insertions only.
- `spec/tools/header_checks/compiler_types.py`: amd64 checks in C and C++ that each typedef is its fallback's type,
  and the -m32 check (gcc-multilib; keke has it. Without it the check prints NOTE and skips).
- D-X.290; release note `docs/release-notes.d/HEADERS-SIZE-TYPE-M32.md`.

## Decisions in force
- No `fast` types, no sig_atomic_t: libc ABI choices. clang-19 gives `short` for `__INT_FAST16_TYPE__` on x86-64, so
  taking it would change the ABI under clang. File-offset types are also out of scope (they follow `_FILE_OFFSET_BITS`).
- ssize_t is `__PTRDIFF_TYPE__`. Rejected: `#define unsigned signed` around `__SIZE_TYPE__`, because it redefines a keyword.

## Open, informational
- Under -m32 our `<stdint.h>` limits and `<inttypes.h>` `PRI*64` still use LP64 values. They are out of this story's
  scope (types only). A follow-up story could take them from `__SIZE_MAX__`, `__INTPTR_MAX__` and the other limit macros.

## Jobs (keke, role n1)
- `headers-size-type-m32-hstm32-gate3`: direct-tier gate on 15d54f65a (gate2 on 4ad775656 was green rc 0; gate1 was killed as stale)
- `headers-size-type-m32-hstm32-plants3`: 2 plants (plants2 on 4ad775656: 2 CAUGHT; plants1: the m32 plant WARN-NO-MSG, which led to the guard-keyed regex). m32-hardcoded-long must be caught by the m32 check;
  ssize-unsigned must be caught by the amd64 check.

## Next step
If a job is red: read `~/logs/<label>.log` on keke. Then run precheck and `ops handback-check`.
