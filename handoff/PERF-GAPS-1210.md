# PERF-GAPS-1210: handoff

Branch `task/perf-gaps-1210` (from origin/next e0ec02283). Planning story: no library code. Output:
`handoff/perf-gaps-1210/README.md` (table of rows above 1.00, sources and freshness, ranking) and four ready briefs
in rank order: DYN-START-FAULTS-LOADER, PRINTF-LOOP-START, DYN-START-INSTR-PROFILE, LIBC-DATA-STARTUP-PAGES.

## Status: INCOMPLETE (one item)
* Done: table and ranking from the 12-10 02:30Z nightly (keke, next 611a2680a, 8.5 h old), coverage check against
  the stories table, four briefs, part L measured (static, current next): **0 gain** (7,321 vs 7,325 instructions
  LANG unset; 20,056 vs 20,052 LANG=C.UTF-8; median of 21; 19 system calls each), so no brief for it.
* Not done: re-measuring the dynamic rows on current next e0ec02283 (LD-ELF-VIEW-ONCE-2, 15:56Z, is not in the
  nightly). shiki cannot run `validation/wl_kits.sh` (no validation build trees: `wl_prep: no link command for
  sort`, job perf-gaps-1210-counts rc 1). The scratch method (jobs perf-gaps-1210-counts-2 and -3: host programs
  with PT_INTERP rewritten to the products) measured the host loader, not libniji's: all three columns equal and
  the host loader's assertion text on a manual run. Those dynamic numbers are discarded and appear nowhere as data.

## Exact next step
Zero tokens: read the 12-11 02:30Z nightly (`keke:~/wl/kits/<next sha>-release/table.txt`), which will include
every 12-10 landing, and replace the nightly columns in README.md; adjust the four briefs' premises if a row moved
across 1.10. Or one `validation/wl_kits.sh e0ec02283...` job on keke or mei (about 50 min).

## Do not redo
* G1a of WL-KITS-RED-CAUSES (setlocale building the dlopen state): already gone (`compat_ctype_objects` reads
  loader-published copies); CTYPE-OBJECTS-NO-LOADER is not needed.
* Part L (`page_zero_unmappable`'s scan): measured 0 on current next.
* A PT_INTERP-symlink re-measure on shiki: it ran the host loader (cause not established); verify the loader in
  use before trusting any repointed-binary count.

Scratch (chisato): `~/w/.scratch/PERF-GAPS-1210/` (nightly table and raw, pg_counts.sh, counts-3.txt). shiki's
/dev/shm scratch is removed.
