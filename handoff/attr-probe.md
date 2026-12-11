# attr_probe declaration-only columns (ATTR-PROBE-DRIFT, ATTR-PROBE-WUR, ATTR-PROBE-WUR-2) handoff

**State:** branch task/attr-probe-wur-2 (stacks on task/attr-probe-wur, itself on task/attr-probe-drift), head
`git log -1` on the branch. Role keke:~/w/r2; job scripts and outputs in keke `~/work/ATTR-PROBE-WUR-2/` (check1.sh:
check in base with the ob lines; obsig.py: the signals each side's ob lines carry; cost.sh: time of the s19 column
test and of check, before and after). Earlier runs: shiki `~/work/attr-probe-wur/`. Decisions D-X.234 (pure/const),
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
  No column reads it; `check` compares it on every signal, so the program's own build with literal arguments is
  still compared in full now that `r` is judged on -Wunused-result and -Wdeprecated-declarations only. On the
  reference (GCC 13.3) only ob lines carry -Wstringop-truncation (strncpy, stpncpy) and -Wformat-truncation=
  (snprintf, vsnprintf): r, nr, f, g and h would not see a header change that loses them (plant
  `fortify-strncpy-n1`). check in base with ob: 2837 functions, 24078 tests, 0 differ.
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

## Open
* format, noreturn, malloc and alloc_size are still measured with builtins on (BUILTIN_SIZE special-cases strdup and
  strndup's alloc_size for that reason). Routed as a backlog item (flag #10831). Moving their tests into a
  DECL_FLAGS unit is the same one-line change per kind; measure the column diff first, as for wur. The ob line keeps
  the builtins-on view compared in check once they move.

## Jobs (keke)
* `attr-probe-wur-2-gate` on 3a203e89d (the code; later commits change handoff/ only): green, 840 passed.
* `attr-probe-wur-2-plants2` (plants dir /dev/shm/claude/ATTR-PROBE-WUR-2/plants-2): `probe-wur-off-skipped` CAUGHT;
  `fortify-strncpy-n1` SURVIVED (n + 1 in strncpy's builtin args keeps check at 0 differ: the truncation warning is
  not lost, or is lost on both sides alike; not yet known which).
* `attr-probe-wur-2-plants` (plants-1): the first strncpy plant (chk form) stopped at header generation (no
  `__strncpy_chk` row in chk-prototypes.tsv): WARN-NO-MSG, replaced.

## Exact next step
The ob line still has no proving plant. 1) Find out why `fortify-strncpy-n1` survives: apply its substitution to a
scratch copy of the tree on keke, regenerate the headers there (the s19 test's `generate`, or `cargo xtask` headers
gen into a scratch dir), and run `~/work/ATTR-PROBE-WUR-2/obsig.py <scratch tree> <keep dir>` (prints the ob
signals per side). 2) Pick a mutation the ob line alone catches from what it shows; candidates: the snprintf /
vsnprintf -Wformat-truncation= path (va form rows in headers/fortify.tsv), or strncpy's `$S0` replaced by a
constant. 3) Replace `fortify-strncpy-n1` in handoff/ATTR-PROBE-WUR-2-plants.txt, run `cargo xtask plants` on it,
commit the results; no code change expected.
