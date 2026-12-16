# HEADERS-M32-DATA-MODEL-2 handoff

Branch `task/headers-m32-data-model-2` (continues `task/headers-m32-data-model`). Role mei:~/w/s1 (gcc -m32 and
clang-19 work there). After a generator change: `cargo xtask headers-gen` on the role, `rsync -rc` its
libc-include/ back, commit.

## Done (review CR-HEADERS-M32-DATA-MODEL-R1)
- Blocking 1: `spec/abi/macro-models.tsv` names the ILP32 width of every long/unsigned long macro whose x86-64
  value is outside 32 bits and that no rule names. `long` (word's value): FP_LLOGB0, FP_LLOGBNAN,
  INT_FAST16/32_MIN/MAX, UINT_FAST16/32_MAX, LONG_MIN/MAX, ULONG_MAX, NODEV, PAGE_MASK, PR_SET_PTRACER_ANY.
  `64` (kept, `...ULL`): LSMT_ROOT. A wide value without a row, or a `64` row in macro-casts.tsv, is a generator
  error. MINLONG/MAXLONG/HIBITL are aliases of LONG_MIN/LONG_MAX, so they need no row.
- Note 1: ILP32 widths are `(__SIZEOF_X__ * __CHAR_BIT__)`; data_model.py runs a `widths-old` unit under -m32 with
  the `*_WIDTH__` macros undefined.
- Notes 2/3: the compiler_type comment and the D-X.290 dev_t/clock_t wording are fixed. D-X.290 (4) states the rule.
- data_model.py `models` unit: every row's value and type, gcc and clang, amd64 and m32 (C).
- Plants: handoff/HEADERS-M32-DATA-MODEL-2.plants (4).

## Open (INFORMATIONAL, out of this leg's scope)
- RLIM_INFINITY (sys/resource.h) is emitted by a path that skips the ILP32 rule. Under -m32 it is
  18446744073709551615UL, which is unsigned long long there, while rlim_t is a 32-bit unsigned long. Fix it
  with a `long` row once that path runs the rule.
- #12971 (BOOL_WIDTH with clang's <limits.h> first): not this story.

## Next step
None beyond landing. Jobs HEADERS-M32-DATA-MODEL-2-gate and -plants on mei prove the head.

## Leg 2 (plants fix)
- Plants run plants3 (head d2aafea tree) had 2 SURVIVED. fixed64-cut-to-word: <linux/mount.h> (6.8 UAPI)
  defines LSMT_ROOT before sys/mount.h's #ifndef fallback, so the check never compiled libniji's definition.
  word-row-kept-lp64: the check read the mutated table itself. Fix (73c48adc4): macro-models.tsv gains a
  `type` column (the C type each value fills); data_model.py asserts sizeof(macro) == sizeof(type) and the
  header's own ILP32/LP64 definition, taken from the generated text (exactly one split definition per row).
- Jobs on the final code head: mei HEADERS-M32-DATA-MODEL-2-gate2, HEADERS-M32-DATA-MODEL-2-plants4.
- SUPERSEDED: -gate (older head, rc 0), -plants/-plants2 (refused/BUSY), -plants3 (2 SURVIVED, fixed).
