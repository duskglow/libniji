# LOCALE-FILES-TRUST handoff (TF-5), leg 4 (LOCALE-FILES-TRUST-3)

Current state: task/locale-files-trust-8 (handoff/LOCALE-FILES-TRUST-8.md). Leg 7 (LOCALE-FILES-TRUST-6)
moved the release layout fix into the bin planner (xtask/src/bins.rs `spread`); leg 8 (LOCALE-FILES-TRUST-7)
reran its jobs on that head; leg 9 (LOCALE-FILES-TRUST-8) merged origin/next, keeping the shared
`open_judged` path beside next's cache-binding guard in ld/trusted.rs. The trust code is otherwise unchanged
since handoff/LOCALE-FILES-TRUST-5.md (leg 6). This page records leg 4; leg 5 is
handoff/LOCALE-FILES-TRUST-4.md.

Branch task/locale-files-trust-3 (stacks on task/locale-files-trust-2, which holds the code).

Code of the story: one shared trusted open in `crates/boundary/src/trusted.rs` (`open_judged`; the
loader's `ld/trusted.rs::open_trusted` is a door over it). Zone and locale readers take the verdict and
report through `niji::trust_report::judge_file` (the second verdict of legs 1-4 is gone); archive, category
files and LOCPATH files are judged (`Source::file`), alias table and charmaps are not (design F7/F9).

This leg (the gate only, no change of behaviour):
- Cause of the s05_ctype_words / s05_ctype_legacy_objects refusals: the C conformance programs run the host
  `localedef` through `system()`, which follows the umask (0664 under 002), so the loader refused their
  locale. All five conformance programs that compile a locale (s04_casecmp_locales, s05_ctype_words,
  s05_ctype_legacy_objects, s06_mbrtowc_quick_ceiling, s08_strto_internal_group) now `chmod -R u=rwX,go=rX`
  the result; the Rust helpers that build locales (reload.rs, s23_time_symbols.rs, strto_internal_group.rs,
  s07_locale_symbols.rs, support/oracle.rs) set modes the same way. No fixture depends on the process umask.
- The rule is unchanged: a locale file writable by group or others is ignored, also in a process that is not
  secure. The report line names the file and the reason ("writable by group or others"); it reaches stderr
  only under `LD_DEBUG=trust` (otherwise the syslog datagram and the marker), as `trust_report` was designed.
- `a_loader_change_does_not_select_the_math_suites` failed because of this branch: `locale.rs` and `trusted.rs`
  named `niji_ld::trust`, a loader edge in boundary modules every build compiles (selftest included), so a
  loader change selected niji-math. They now name `niji_trust::trust` (same types; boundary gets the
  `niji-trust` dependency, lock files updated). Plant `locale-via-ld`.
- The four niji-products failures of the first gate (printf corpus, catalogs, fstree, iconv) came from the
  same fixture cause: all of niji-products passes in the gate on this head.
- Plants: handoff/LOCALE-FILES-TRUST-3-plants.txt (4 CAUGHT, 2 EQUIVALENT with reason: s04/s06 compile a locale only when the host lacks it; the role host has it); the earlier file LOCALE-FILES-TRUST-plants.txt was rerun on this head (9 plants: 7 CAUGHT, 1 CAUGHT (timeout), 1 EQUIVALENT).
- The programs also check the modes themselves (`test -z "$(find ... -perm /022)"`), because on a host whose system archive holds the locale a refused fixture fell back to the archive and the program still passed.
- Jobs on the final head (host mei): locale-files-trust-3-gate3, -plants5, -plants6. Superseded: -gate, -gate2 (before the programs checked modes), -plants, -plants2, -plants3, -plants4 (failed or survivors before the check and the umask in the commands).

Not done / open: no iconv_open-level test of a 0666 charmap; no setlocale before/after counts; D-X.253 record
not written (the trace check reports it, report-only).

Do not redo: the fixture fixes above, the dependency change. Long jobs run detached (jobrun, jobwait).

## Leg 9 (merge only)
Branch task/locale-files-trust-9. Merged origin/next (929ae794c): reload.rs and s23_time_symbols.rs conflicted;
kept next's `scratch::system_modes` and dropped this chain's duplicate chmod. Precheck green; plants rerun with
LOCALE-FILES-TRUST-7-plants.txt (the older -plants.txt patterns no longer match sites; not touched).
Pre-existing: the empty-main instruction bound red is next's own (EMPTY-MAIN-BOUND-DRIFT).
