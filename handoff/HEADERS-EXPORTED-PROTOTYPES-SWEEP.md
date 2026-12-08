# HEADERS-EXPORTED-PROTOTYPES-SWEEP handoff

Branch task/headers-exported-prototypes-sweep, from origin/next 392fd46d8 (HEADERS-NSS-CONFIGURE-LOOKUP landed).
Head: see handoff/reports/HEADERS-EXPORTED-PROTOTYPES-SWEEP.json. Status: complete; no header changed.

## What changed
- `spec/tools/export_decl_sweep.py`: the black-box sweep. Candidates are versions.tsv default FUNC exports outside
  GLIBC_PRIVATE (3561 names), checked against the 246 public headers of plan/headers-inventory.tsv. Each header gets one
  unit that takes each name's address under `-std=gnu17 -D_GNU_SOURCE -Werror=implicit-function-declaration`. Only
  hp.Unit's reading (exit status, error line numbers in the unit). `--include DIR` probes libniji, `--compare` diffs
  two runs, and `--libs DIR` compares the candidates with the built objects' exports.
- `spec/abi/export-decls.tsv`: the reference run (7773 pairs; provenance.d fragment).
- `spec/tools/header_checks/exports.py`, run by header_check.py. Units (`exported prototypes <h>`, config gnu, one
  per shipped header) take the address of every stock-declared name outside the accept list. problems() checks four
  things: table coverage against versions.tsv, unshipped headers, accept rows must be reserved.tsv-omitted names and
  not stale, and the ceiling of 46.
- `headers/export-decls-accept.tsv` (46 rows), differences fragment
  `behaviour/exported-reserved-functions-without-a-prototype.md`, decision D-X.205, table_keys.tsv lines.

## Sweep table (mei, glibc 2.39, GCC 13.3)
- Before (next 392fd46d8, staged headers): 128 stock pairs missing in libniji, 46 names in 26 headers, all reserved
  `__x` (the __isnan/__isinf/__finite/__fpclassify/__signbit/__issignaling/__iseqsig families incl. f/l/f128,
  __clog10*, __mempcpy, __stpcpy, __stpncpy, __strtok_r, __memcmpeq, __asprintf, __dcgettext, __dgettext,
  __argz_*, __getpgid, __sysv_signal, __getpagesize, __monstartup). 0 ordinary names. 81 pairs libniji declares
  where stock does not (not part of this story).
- After: unchanged by ruling #9341 (option B: keep them omitted, accept list, no header change). Enforced pairs
  missing: 0 (header_check `exported prototypes`: 0 failed of 185).

## Decisions in force
- Ruling #9341: the reserved names stay omitted. A name leaves the accept list only when a package needs it,
  with its own reserved.tsv emit row and decision (R-H3).

## Open / informational
- versions.tsv lists dlmopen@@GLIBC_2.34, _dl_mcount_wrapper, _dl_mcount_wrapper_check (libc) and _dl_mcount (ld.so)
  at a default version, but the built objects do not export them (`export_decl_sweep.py --libs target/niji`).
- `issignaling` on long double: with stock headers our probe object references __issignalingl; with libniji's
  (`__builtin_issignaling`) it references nothing. No callsites row covers the macro.
- The 81 extra pairs (libniji declares, stock does not) were not examined.

## Not to redo
- The sweep: rerun only when versions.tsv gains a default FUNC export (the check names it).

## Next step
None for this story.
