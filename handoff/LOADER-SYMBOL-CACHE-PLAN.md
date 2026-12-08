# LOADER-SYMBOL-CACHE-PLAN: is a loader symbol cache worth it (planning, doc only)

Branch `task/loader-symbol-cache-plan` from origin/next 70c0bf170; role mei `~/w/s3` (Skylake-SP). Deliverable:
`docs/plans/LOADER-SYMBOL-CACHE.md`. No product code.

## Decisions in force
* Coordinator (#9438, 22:44Z): agreed that D-27.96's (D) premise ("few duplicate references") is false; story
  LD-SYMBOL-INDEX-MEMO (74) is briefed to build the per-object symbol-index memo. This plan puts the memo first and
  estimates what a persistent cache adds on top of it (estimate from static counts; the memo is not built yet).
* Plan's recommendation: no persistent cache now (O4 stays an experiment row); memo (O1), then lazy binding (DL-20,
  O2), then the quick walk's own leftovers (D-27.96).

## Measurement kit (mei `~/work/loader-symbol-cache-plan/`)
* `measure.py OUT CASES` (perf stat instructions:u median, perf record -c 2003 by DSO; libniji's loader by function;
  the reference by DSO only and `LD_DEBUG=statistics`), `cases.tsv`, `dups.sh LOADER LIBPATH PROG` (symbolic
  relocations vs distinct symbols per object), `mkroot.sh` (trixie root from the local mirror: gtk-3-examples,
  inkscape, kcalc, qt6-qpa-plugins, python3-numpy, gstreamer tools/base/good; at `/mnt/raid/claude/loader-symbol-cache-plan/root`),
  `counts.sh` (the counts job), `rootcounts.sh` (root then counts).
* Jobs: `loader-symbol-cache-plan-so` (release products, rc 0); `-root` (rc 1: keyring unreadable to the unshared
  build; fixed) and `-counts` (rc 1: started before the products existed) are superseded by `-counts-2`.
* A probe with the older release-dyn kit (3c03c210, before a 35-line reloc.rs change) gave the first host rows
  (vim, python C extensions); the final rows come from `-counts-2`.

## Not to redo
* The duplicate-reference finding (libpython3.12: 16,020 symbolic relocations, 725 distinct symbols).
* The decisions survey: D-27.77 (B), D-27.96 (B)-(D), design §20, R14-7/DL-20, open-questions "experiment rows".

## Exact next step
Done: the plan has the counts-2 numbers. Next (not this story): LD-SYMBOL-INDEX-MEMO (briefed), then the D-27.96 walk leftovers;
the cache experiment only after the owner's ruling (plan section 5). Rerun numpy and the gstreamer rescan for the memo's proof.
