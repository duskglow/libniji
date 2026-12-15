# TRUST-MSEAL handoff

Branch `task/trust-mseal`, stacked on `task/locale-files-trust-5` (LOCALE-FILES-TRUST-5, not on next yet).

## What is in force

* Scope per the coordinator note (threat model G2, review RV19): only the locale archive and category files the
  trust verdict accepted are sealed. The ldconfig cache and the preload file are NOT sealed (the loader unmaps their
  views at start-up end, `dlopen` maps and unmaps its own cache view).
* Seal point: `global_locale::Mapper::kept(addr, len, locale)`, called at the two places a new mapping is recorded for
  the rest of the process (`Files::file_as`, `Files::revisit`), after the paths that unmap a just-made mapping.
  `boundary::locale::Glue::kept` seals only `locale == true`, `len != 0` (alias table and charmaps are not judged).
* `crate::trusted::seal_kept`: the first `ENOSYS` or `EPERM` sets `SEAL_OFF` for the process; other errors leave
  the view as it was; nothing is reported. `raw::mseal` uses number 462 through `raw::syscall` (not in
  `csys/syscalls.tsv`: the hosts' 6.8 UAPI headers lack `__NR_mseal`, so csys-gen would refuse it).
* D-X.286 (decision row), design note in `docs/plans/TRUSTED-FILES-DESIGN.md` (what is and is not sealed, fork and
  exec), release note `docs/release-notes.d/TRUST-MSEAL.md`.
* Test: `locale_products::accepted_locale_files_are_sealed_where_the_kernel_can` with
  `crates/core/tests/oracle/locale_seal.c`. On 6.8: mprotect/munmap succeed as on the reference, strace shows one
  `mseal` call per process. On 6.10+: every mapping must give `EPERM EPERM` (never run: no lab build host has 6.10+).
* Plants: `handoff/TRUST-MSEAL-plants.txt` (3, all caught through the strace count on 6.8).

## Open

* RULING NEEDED: a differences fragment for "libc's locale mappings refuse munmap/mprotect on 6.10+" (recommend a
  row with no compat flag: no program can rely on unmapping libc's own locale data; residual X7, checkpoint tools).
* The sealed half has never run on a 6.10+ kernel. Before landing for Yohane, run the test on one (threat model S6/X7
  also asks for a checkpoint tool probe there).

## Next step

Wait for or check the jobs named in the hand-back; nothing else is left on this story.
