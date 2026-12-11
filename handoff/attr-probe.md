# attr_probe pure/const (ATTR-PROBE-DRIFT) handoff

**State:** branch task/attr-probe-drift, head `git log -1` on the branch (b6035d263 + the hand-back commit). Role
shiki:~/w/sh4; job scripts and analysis in shiki `~/work/attr-probe-drift/` (dump.py: per-test results as JSON;
analyze.py / coldiff.py: pure and column diffs vs the committed table; merit.c: run-time errno/rounding probe).
Decision D-X.234; provenance fragment spec/abi/provenance.d/ATTR-PROBE-DRIFT.txt.

## Cause (per test, on the reference, GCC 13.3)
* 30 committed-const double functions left empty by a full run: `r` (its -Wunused-value seeded pure) went through
  tgmath.h's type-generic macro of the same name (libniji shipped tgmath.h 11-25, after the pure column of 11-23);
  `ct` and `bp` only upgrade an already-seeded pure. Isolated `floor(1);` warns, with tgmath.h included it does not.
* 152 complex.h rows "const": new rows (complex.h also shipped 11-25), never probed before; `r`, `ct`, `bp` read the
  compiler's builtin knowledge (complex builtins are const without -frounding-math). With -fno-builtin the reference
  keeps the errno check after cacos and cexp, so the declarations carry neither attribute.
* The same builtin reading made the committed const on cos, sin, tan, asinh, atan, cbrt, erf, tanh, fma, rint,
  nearbyint and nan (all float types) and pure on isw*/tow*: not the declaration's.

## Fix (by construction)
Pure tests `p` ((F)(..), -Wunused-value), `pd` (pure redeclaration) + `ct`, and the errno veto `e` run with
`PURE_FLAGS = ("-fno-builtin",)` and call `(F)(..)`; `r` keeps wur/deprecated only. `check` compares p and e lines on
their own signal (`SIGNALS`). `table --columns` takes any subset of `COLUMN_KINDS` (nonnull, pure) and compiles only
those tests; the s19 test `nonnull_and_pure_columns_are_the_probes` now pins the pure column too.
Result: pure column only: 96 const->'', 14 1->'', 76 ''->const (htonl/htons/ntohl/ntohs, isinf, isnan, 70 stdc_*).
stdbit.h.in's inline definitions take `@@attrs(NAME)`. check base: 2837 functions, 0 differ.

## Open
* wur column is still measured with builtins on: under -fno-builtin the reference's abs/labs/llabs declarations warn
  -Wunused-result and strdup/strndup do not (libniji: the reverse); a follow-up should apply the same rule to wur.
* Not done: the other five configurations of `check` (gnu, default, fortify2, c++, c++-fortify3) on the new p/e lines.

## Exact next step
`~/bin/jobwait attr-probe-drift-gate attr-probe-drift-plants` on shiki; green: hand back. A red plant: read
`~/logs/attr-probe-drift-plants.log` and the plants dir /mnt/zram/claude/ATTR-PROBE-DRIFT/plants-1.
