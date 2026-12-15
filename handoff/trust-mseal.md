# TRUST-MSEAL handoff

Branch `task/trust-mseal`, stacked on `task/locale-files-trust-5` (1c2b85aa2; sync with
`--base origin/task/locale-files-trust-5`). LOCALE-FILES-TRUST-6 (5fed5dbb1, WIP) has not landed: no rebase yet.

## What is in force

* Scope (threat model G2, RV19): only the locale archive and category files the trust verdict accepted are sealed
  (`global_locale::Mapper::kept` -> `boundary::locale::Glue::kept` -> `crate::trusted::seal_kept` -> cold `seal_now`).
  The ldconfig cache, the preload file, dlopen's cache view, charmaps and the alias table are not sealed (design doc).
* `SEAL: AtomicU8` (UNASKED, ON, OFF). The shared seccomp check (`niji::system::seccomp_filtered`, also used by aio) runs
  once, before the first `mseal` (ruling #12737). Filter -> OFF + one report; `ENOSYS` -> OFF silently; `EPERM` -> OFF
  + one report (`niji::trust_report::report_not_sealed`, `not sealed FILE (REASON)`).
* Tests in `locale_products` (sealed where the kernel can; kill filter; systemd system-service profile). D-X.286,
  design note, release note.
* This leg: restored sections 5 to 8 of `docs/plans/TRUSTED-FILES-DESIGN.md` (311f5d946 had dropped 123 lines; the
  file now differs from the base by the 19 added lines only). Plants file: `msg:status Some\(159\)` (the bare
  parentheses were a regex group, so the two filter plants read WARN-NO-MSG although caught).

## Results

* gate-4 (13a2c1cd2; code unchanged since): GREEN, 10199 passed.
* plants-5 (66cab7aaf): 5 CAUGHT; plants-6 (same code, the two fixed messages): seal-under-filter, seal-system-service
  CAUGHT. 7 of 7.
* counts-head-2 (66cab7aaf, release, `NIJI_LAYOUT_TRACE=ungrouped`: the traced release build stops on the
  WINDOW-BIN-BYTES red that the base has too, mode tool 3 windows > 2): niji instructions:u startup_instr_c 2084,
  startup_instr_setloc 70505, startup_instr_printf 75166, startup_instr_wctype 70979, startup_kinstr_c 193880,
  setlocale_en_us_repeat 134.1, newlocale_free 12311.6 (the agent scratch `counts/head.tsv`; mei `target/niji/bench/counters.tsv` until rebuilt).
* `cargo xtask test` (trust-mseal-test): 8039 passed, 2 failed, both `hot_text_products`:
  `init_zero_fault_calls_hold_at_every_text_phase` (also red in the base CI log ci-gate-ebf69422b-1797305938) and
  `init_second_bindtextdomain_gettext_takes_no_text_fault` (rebind probe: `the probe did not count: "faults -1"`;
  not in that base log). Rerun alone (trust-mseal-hottext-head): the same 2, every time.

## Pending (started at hand-back)

* `trust-mseal-base` on mei:~/w/s1 synced to the base (1c2b85aa2), kind baseline: the same counts and
  `cargo xtask nextest --test hot_text_products`. Read `~/logs/trust-mseal-base.log`: if the base fails the same two
  tests, they are inherited; if the base passes bindtextdomain, this story breaks the rebind probe: find why.

## Open ruling

"Once per process" (#12737) means a filter installed AFTER the first seal (6.10+ only) is not seen; a later `setlocale`
that loads a new file calls `mseal`, and a kill filter kills the process. Recommendation: cache only the OFF answer
(do not store ON): the same cost on 6.8 (ENOSYS turns sealing off at the first call), one procfs read per sealed locale
file on 6.10+. Not testable on 6.8.

## Next step

Read trust-mseal-base; compare startup_instr_setloc and setlocale rows with head (expected: + one procfs `Seccomp:`
read + one failed mseal per process that loads a locale file; startup_instr_c unchanged); decide the bindtextdomain
question as above; then hand back.
