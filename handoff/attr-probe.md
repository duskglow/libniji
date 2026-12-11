# attr_probe declaration-only columns (ATTR-PROBE-DRIFT, ATTR-PROBE-WUR, ATTR-PROBE-WUR-2, -3) handoff

**State:** branch task/attr-probe-wur-3 (task/attr-probe-wur-2's head plus text fixes; stacks on task/attr-probe-wur;
task/attr-probe-drift has landed), head `git log -1` on the branch. Role keke:~/w/r2; job scripts and outputs in keke
`~/work/ATTR-PROBE-WUR-2/` (check1.sh: check in base with the ob lines; obsig.py: the signals each side's ob lines
carry; cost.sh: time of the s19 column test and of check, before and after) and `~/work/ATTR-PROBE-WUR-3/`
(n1probe.sh: why plant fortify-strncpy-n1 survived). Earlier runs: shiki `~/work/attr-probe-wur/`. Decisions D-X.234 (pure/const),
D-X.237 (wur/deprecated, the ob line); provenance fragments spec/abi/provenance.d/ATTR-PROBE-DRIFT.txt,
ATTR-PROBE-WUR.txt.

## Decisions in force
* Every attribute that is interface form is read from the declaration alone, in units built with `DECL_FLAGS`
  (-fno-builtin): `r` (wur, deprecated) and `e` share one unit; `p`/`pd`/`ct` (pure, const); `n`/`rn` (nonnull);
  `s`/`fa` (sentinel, format_arg). The r, p, ct, e and n tests call `(F)(..)`; rn, s and fa call `F(..)` (a
  function-like macro of the same name still expands there). `results()` builds those units from one `decl` list;
  only `f`/`g`/`h` (format), `nr`/`nz`/`nv` (noreturn), `ma` (malloc), `as` (alloc_size), `bp` and `ob` stay in the
  unit with builtins.
* `ob` (CR-ATTR-PROBE-WUR-R1 blocking 1): `F(..)` with literal arguments, builtins and macros on, the old `r` line.
  No column reads it; `check` compares it through `decided()` only, on the DECIDED signals (the options a
  declaration's own attributes decide), as for f, h and nr, now that `r` is judged on -Wunused-result and
  -Wdeprecated-declarations only. The middle end's warnings (-Wstringop-*, -Wformat-overflow=,
  -Wformat-truncation=) are reported as open, not compared. Every pointer but a `const char *` (the literal "x") is
  `v[k]`, of unknown size, so no fortify check knows a destination's size on an ob line. check in base with ob:
  2837 functions, 24078 tests, 0 differ. ob runs in base only (outside base only n and rn run); base is built with
  `_FORTIFY_SOURCE=3` (CONFIGS, cfg_flags); gnu, default and c++ have it off.
* What ob adds today (obsig.py, GCC 13.3 reference): beyond nr (and wur/deprecated), ob lines carry only
  -Wstringop-truncation (strncpy, stpncpy), -Wformat-truncation= (snprintf, vsnprintf),
  -Wimplicit-function-declaration (gets, sched_getattr, sched_setattr) and -Wincompatible-pointer-types (mbsrtowcs,
  mbsnrtowcs). None is DECIDED: check reports them as open and never compares them, so no header defect is
  known that ob alone catches; it guards the builtins-on literal-argument view for a later header or compiler.
  Plant `ob-strncpy-not-builtin` (strncpy with a `long` count is silently not GCC's builtin in a system header,
  and its literal call loses -Wstringop-truncation) is declared equivalent to record this. wur/deprecated on ob vs
  nr (builtins on) not compared by obsig.
* `table --columns` takes any of `COLUMN_KINDS` (nonnull, pure, wur, deprecated); the _FORTIFY_SOURCE-off r rerun
  (`wur_off`) runs only when the wur column is written. The s19 test, now
  `nonnull_pure_wur_and_deprecated_columns_are_the_probes`, pins all four.
* wur result (GCC 13.3): abs, labs, llabs '' -> fortify; malloc, calloc, aligned_alloc 1 -> fortify; strdup, strndup
  1 -> ''. With builtins on the compiler supplies the check for the allocation builtins and folds a constant abs
  call, so a default build sees no change; a -fno-builtin build now matches the reference.

## Cost (keke, Zen 1, CPU seconds user+sys; wall time shared with other jobs, so CPU is the comparable figure)
* s19 column test's probe (`table --columns`): origin/next (nonnull,pure) 178.5 s (wall 141 s); now
  (nonnull,pure,wur,deprecated: the r corpus and the gnu `wur_off` rerun) 245.7 s (wall 188 s): +67 s CPU, +47 s
  wall, paid by every gate that selects s19 (story gate trend alert: an input). A cut would share one gnu
  `declared()` between `nn_sets` and `wur_off`; not measured.
* `check` in base: without ob 183.2 s (wall 101 s), with ob 195.1 s (wall 105 s): +11.9 s CPU (+6.5%).

## Checked, not to redo
* The base commit's probe reproduces the committed table (full run, 0 cells differ): the 8 cells come from the change.
* `r` as F(..) (macros on) and as (F)(..) write the same table.
* check on the ATTR-PROBE-WUR probe: base, gnu, default, fortify2, c++, c++-fortify3 all 0 differ. Outside base,
  check runs only the nonnull tests by design (ob included: base only); wur without _FORTIFY_SOURCE is pinned by the
  table's gnu rerun (`wur_off`).

## Why the n + 1 plant survived (verified, ATTR-PROBE-WUR-3)
* keke `~/work/ATTR-PROBE-WUR-3/n1probe.sh` (job `attr-probe-wur-3-n1probe`, rc 0): `headers-gen --out` with and
  without the plant's fortify.tsv mutation (`__builtin___strncpy_chk ($0, $1, $2 + 1, $S0)`); only string.h
  differs, so the mutation does reach the base build (`_FORTIFY_SOURCE=3`). `check --kinds ob` (base) exits 0 on
  both. Its open line is `-Wimplicit-function-declaration x2` on the plain headers and
  `-Wimplicit-function-declaration x2, -Wstringop-truncation x1` on the mutant. So the mutant changes one ob line's
  -Wstringop-truncation, which is open, not compared. No -Wstringop-overflow appears (the destination is `v[0]`, of
  unknown size). The s19 test reads `check`'s rc only, so the plant survives.
* For the next move (format, noreturn, malloc, alloc_size; #10831): check compares no fortify size warning
  anywhere. No probe line passes an object of known size as a destination, and those warnings are not DECIDED.

## Open
* format, noreturn, malloc and alloc_size are still measured with builtins on (BUILTIN_SIZE special-cases strdup and
  strndup's alloc_size for that reason). Routed as a backlog item (flag #10831). Moving their tests into a
  DECL_FLAGS unit is the same one-line change per kind; measure the column diff first, as for wur. The ob line keeps
  the builtins-on view compared in check once they move.

## Jobs (keke)
* ATTR-PROBE-WUR-3 (text only: the ob docstring, the check comment, D-X.237, this note and the WUR-2 report):
  `attr-probe-wur-3-gate` (direct tier) and `attr-probe-wur-3-plants` (handoff/ATTR-PROBE-WUR-2-plants.txt
  rerun on the unchanged code; results in handoff/ATTR-PROBE-WUR-3-plants.txt) on c2e4f235d, whose tree the later
  commits change in handoff/ only; `attr-probe-wur-3-n1probe` (above).
* `attr-probe-wur-2-gate` on 3a203e89d (the code; later commits change handoff/ only): green, 840 passed.
* `attr-probe-wur-2-plants4` (plants-4; the final plants file): `ob-strncpy-not-builtin` (equivalent) and
  `probe-wur-off-skipped`; results in handoff/ATTR-PROBE-WUR-2-plants.txt.
* Superseded: `attr-probe-wur-2-plants3` (the same strncpy plant with a msg: SURVIVED, because the truncation signal
  is open, not compared); `attr-probe-wur-2-plants2` (`fortify-strncpy-n1` SURVIVED; see "Why the n + 1 plant
  survived"); `attr-probe-wur-2-plants` (chk-form plant failed at header
  generation, WARN-NO-MSG).
* How the plant was chosen: keke `~/work/ATTR-PROBE-WUR-2/bt.sh` compiles a literal and an opaque strncpy call
  against four declarations (size_t, long, asm label, access attribute); only `long` loses -Wstringop-truncation.

## Exact next step
None in this story: review and landing. Ruling #10928 kept ob. Open item above stays routed (#10831). Not done
(the brief allowed text fixes for R2 blocking 1-2 only): R2 note 1 (give nr literal arguments instead of ob),
note 2 (skip ob in a full `table` run) and note 4 (handoff/ATTR-PROBE-WUR-plants.txt filters on the old test name
`nonnull_pure_and_wur_columns_are_the_probes`; a rerun would match no test and every plant would survive).
