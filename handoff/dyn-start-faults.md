# DYN-START-FAULTS-ATTRIBUTE handoff

* Branch `task/dyn-start-faults-attribute`, based on next `6b761cb1e`. Planning story: one document,
  `docs/plans/DYN-START-FAULTS.md`. No product change. JOBS: none.
* Measured on keke (role n1). Job `dyn-start-faults-attribute-so` built the shipped-profile products of `6b761cb1e`
  (rc 0, 14 min). Probes and maps are in `keke:~/work/DYN-START-FAULTS-ATTRIBUTE/`: `rec.sh` records, `classify.py`,
  `group.py` and `anon.py` attribute, `relpages.py` gives relocation pages, `est.py` the geomean estimates, and `kit-next/`
  holds the nightly kit binaries with the product path rewritten to the current-next products (same length).
  `en/` and `c/` hold the maps and counts.
* Decisions in force: the nightly's environment is `LANG=en_US.UTF-8`, and that is the case the per-start numbers
  reproduce (ls 77/100). Under C.UTF-8, ls is already at parity.
* Result: +22/+27/+25/+36 (ls/sed/bash/gawk, en) attributed per mapping, within 2 of the measured total on every
  program. The causes, largest first: heap start footprint (E2), UTF-8 locale start (E6), libc relocated pages
  (E1, 11 vs 6, exact), loader stack (E3), ld.so layout (E4, E5).
* What not to redo: the attribution. Rerun `rec.sh` plus `group.py` against a new build to check any fix.
* Open questions: does `.data1` get written after relocation anyway (F4's 0 to 2)? Is the 68 KiB block the
  initial TLS block? Why does ld.so relro fault 3 times on 2 written pages?
* Exact next step: the coordinator picks briefs from the section 4 ranking. F1 (heap start footprint) needs a heap
  design ruling first, because it changes "a page per class" (HEAP-DESIGN-ANALYSIS). F4's `.got` straddle is the
  cheapest certain fix (−1 per start, S).
