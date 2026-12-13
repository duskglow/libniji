# HEADERS-TYPEDEF-SPELLING (libniji#35): declarations spell the typedef names

Branch `task/headers-typedef-spelling`, jobs proven on head 4fc521b8f9 (later commits: handoff only). Role mei:~/w/s1. Jobs: `headers-typedef-spelling-gate-3`,
`headers-typedef-spelling-plants-3`, 4 of 4 caught (plants file `handoff/HEADERS-TYPEDEF-SPELLING-plants.txt`).

## Cause and fix (D-X.272)

`spec/abi/prototypes.tsv` already records the reference's `-aux-info` spelling (`size_t`, `__pid_t`). headers-gen's
`Gen::declaration` passed every word through `resolve()`, which replaces a scalar typedef with its base type. Now
`Gen::spelled` keeps the name: a standard name where the header shows that typedef in every configuration that shows
the function (visibility.tsv), else its reserved twin (`__ssize_t`) when typedefs.tsv has one of the same type, else
the base type; reserved names get their typedef emitted, as non-scalar ones already did. A call bound to the
large-file twin (`lseek64`, callsites.tsv) spells the twin's prototype (`__off64_t`) when every differing word is a
scalar typedef of the same type (`twin_declaration`; `glob64_t`/`__ftw64_func_t` are other types, so glob and ftw keep
their own declaration). Tabled spellings fixed too: `headers/redirects.tsv` (XSI strerror_r takes `size_t`), and `__gwchar_t` (wcstoimax,
wcstoumax) is spelled and typedef'd (`typedef __NIJI_WCHAR __gwchar_t`) instead of expanding the macro.
NOT fixed: getpriority/setpriority (hand-written in `headers/sys/resource.h.in`, `unsigned int`). Spelling `id_t`
there broke the strict configurations (first gate, superseded): libniji's <sys/resource.h> does not define `id_t`
everywhere visibility.tsv says it shows it. That is a separate visibility gap; listed with reason `scope:`. Next story:
make sys/resource.h own id_t as visibility.tsv says, then spell `id_t` and drop the two rows.

## Check (systemic)

`spec/tools/header_checks/typedef_spelling.py`, auto-loaded by header_check (a `problems(ctx)` module; standalone
too). It compiles every header of the slice tables alone with `gcc -aux-info`, in every non-rejected C configuration
(`-aux-info` is C only: C++ configurations are not covered), and compares each position (return, each parameter)
with prototypes.tsv, overridden per configuration by `spec/abi/prototype-spellings.tsv` (27 rows: the reference's own
per-configuration spellings, made by the same tool with `--include /usr/include --system --rows`, a black-box
probe; glibc 2.39 / gcc 13.3). header_check itself still reads no reference header: the reference side is that
recorded table. About 13 s wall, 55 s CPU on mei (246 headers x 33 configurations).

Results (mei):
* before the fix (origin/next's libc-include): 975 `base` FAILs, including every row of the issue's table (malloc,
  read, getpid, time, lseek, ...).
* after: 0 FAILs. Listed in `headers/typedef-spelling-listed.tsv`: getpriority and setpriority parameter 2 (`scope:`, above); (`twin:`) lockf parameter 3 is `__off_t`
  where the reference spells `off_t` (GNU/default configurations), lockf64 parameter 3 `__off64_t` for `off64_t`
  (gnu, lfs64). Same types; prototypes.tsv's spelling; one declaration for every configuration.
* libniji vs the reference compared per configuration (scratch script, both sides' `--rows` dumps): the only
  differences left are the lockf and get/setpriority rows.

## Not done / open

* bindgen (step 3): not installed on mei, keke or shiki; not installed by this run (an outside crate fetch). The
  aux-info check is the bar. Next: with bindgen on a host, run it over stdlib.h string.h stdio.h unistd.h time.h.
* No ABI change: only spellings of the same types; libc-include changes only, the abi-gen layout tests unchanged.
  Symbol tables of the products were not compared separately.

## Next step

Land after gate and plants are green; ask Yohane to rebuild mesa 25.0.7 (rusticl) against the snapshot.
