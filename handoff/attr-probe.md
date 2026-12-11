# attr_probe declaration-only columns (ATTR-PROBE-DRIFT, ATTR-PROBE-WUR) handoff

**State:** branch task/attr-probe-wur (stacks on task/attr-probe-drift), head `git log -1` on the branch. Role
shiki:~/w/sh4; job scripts and outputs in shiki `~/work/attr-probe-wur/` (exp1.sh/exp2.sh: full table runs, new probe,
the F(..) variant and the base commit's probe; coldiff.py: per-column diff of two tables; configs.sh: check in all six
configurations). Decisions D-X.234 (pure/const), D-X.237 (wur/deprecated); provenance fragments
spec/abi/provenance.d/ATTR-PROBE-DRIFT.txt, ATTR-PROBE-WUR.txt.

## Decisions in force
* Every attribute that is interface form is read from the declaration alone: the `r` (wur, deprecated), `p`/`pd`/`ct`
  (pure, const), `e` (errno veto), `n`/`rn` (nonnull), `s`/`fa` (sentinel, format_arg) tests call `(F)(..)` in units
  built with `DECL_FLAGS` (-fno-builtin). `results()` builds those units from one `decl` list; only `f`/`g`/`h`
  (format), `nr`/`nz`/`nv` (noreturn), `ma` (malloc), `as` (alloc_size) and `bp` stay in the unit with builtins.
* `table --columns` takes any of `COLUMN_KINDS` (nonnull, pure, wur, deprecated); the s19 test
  `nonnull_pure_wur_and_deprecated_columns_are_the_probes` pins all four.
* wur result (GCC 13.3): abs, labs, llabs '' -> fortify; malloc, calloc, aligned_alloc 1 -> fortify; strdup, strndup
  1 -> ''. With builtins on the compiler supplies the check for the allocation builtins and folds abs, so a default
  build sees no change; a -fno-builtin build now matches the reference.

## Checked, not to redo
* The base commit's probe reproduces the committed table (full run, 0 cells differ): the 8 cells come from the change.
* `r` as F(..) (macros on) and as (F)(..) write the same table.
* check on the final probe: base, gnu, default, fortify2, c++, c++-fortify3 all 0 differ. Outside base, check runs
  only the nonnull tests by design; wur without _FORTIFY_SOURCE is pinned by the table's gnu rerun (`wur_off`).

## Open
* format, noreturn, malloc and alloc_size are still measured with builtins on (BUILTIN_SIZE special-cases strdup and
  strndup's alloc_size for that reason). Moving their tests into a DECL_FLAGS unit is the same one-line change per
  kind; measure the column diff first, as for wur.

## Exact next step
None for this story once `attr-probe-wur-gate` and `attr-probe-wur-plants` are green on shiki (logs
`~/logs/attr-probe-wur-{gate,plants}.log`, plants dir /mnt/zram/claude/ATTR-PROBE-WUR/plants-1).
