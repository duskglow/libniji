# HEADERS-USE-MACROS handoff (libniji#40)

Branch `task/headers-use-macros-2` (continues `task/headers-use-macros`); head: see handoff/reports/HEADERS-USE-MACROS-2.json.
Role shiki:~/w/sh3.

## Done
- `xtask/src/headers/cond.rs`: `USE_NAMES` maps each level threshold that has a reference `__USE_*` name to that name.
  `Lit::render` tests that name **or any higher name of the same column** (the levels nest, and the condition search
  relies on it). Example: the POSIX 199309 gate is
  `(defined __USE_POSIX199309 || defined __USE_POSIX199506 || defined __USE_XOPEN2K || defined __USE_XOPEN2K8)`.
  features.h defines each name exactly when its level holds (unit test `use_names_follow_features_levels`, which now
  also checks that an extra disjunct is implied by an earlier level raise and that the governing directive is an `#if`).
  libc-include regenerated.
- Hand-written gates: sys/stat.h.in (`st_atime` etc.) tests the names. sched.h.in keeps its level gate for <time.h>.
  The reference's <sched.h> drops <time.h> under a program's `__USE_XOPEN2K` in c17 but shows `locale_t` under
  `__USE_XOPEN2K8`. No one gate reproduces both, and a name gate also hid `daylight` under `__USE_MISC`. Its 28 `-`
  rows (sched.h, spawn.h) are now on the known list.
- `spec/tools/use_macro_probe.py`: black-box probe, modes -std=c17 and -std=gnu17; reference output in
  `spec/abi/use-macro-effects.tsv`. `features.d/10-program-use.py`: one unit per (macro, mode, header), plus the #40
  ipmitool order. Known differences: `headers/use-macro-known.tsv`.
- D-X.1003 and the release note `docs/release-notes.d/HEADERS-USE-MACROS.md` (one note for both legs) are updated.

## Review CR-HEADERS-USE-MACROS-R1 (blocking 1): fixed
- The first leg's handoff got this wrong. Of the 28 include-error groups, 12 were **new**: rendering a name alone broke
  them (`__USE_XOPEN2K` c17: pthread.h, sched.h, spawn.h, sys/timerfd.h, thread_db.h, threads.h, time.h;
  `__USE_POSIX199309` c17: arpa/nameser.h, resolv.h, signal.h, sys/param.h, sys/signal.h). The family rendering fixes
  all 12. The check holds 10 of them, which are no longer on the known list. The `__USE_XOPEN2K` c17 groups of
  sched.h and spawn.h still have all 14 of their rows on the known list (sched.h keeps its level gate, see above), so
  they get no unit. Only the one-off regression check below shows they compile. The other 16 (`__USE_GNU`/`__USE_MISC`)
  predate this story.
- Regression check (one-off, script outside the tree): compile status of every (probed name or none, -std=c89/c99/c11/
  c17/gnu89/gnu17, public header) on origin/next's libc-include against this branch's: 39,852 units per tree. 0 that
  compiled on next fail now (776 failed on both).
- Review notes: 1 (test does not check the implication) fixed; 2 (hand-written gates) fixed for sys/stat.h (sched.h: see above),
  and assert.h is left as is (ISO C levels, `__USE_ISOC11` is not in EVIDENCE); 3 (other modes not probed against the
  reference) is open, see below.

## Open (follow-up story)
- 4,033 known rows (headers/use-macro-known.tsv), mostly `__USE_GNU`/`__USE_MISC` under -std=c17 (`*_WIDTH`, `timeradd`
  in lastlog.h), pthread typedefs under `__USE_UNIX98`/`__USE_XOPEN2K`. 16 whole headers do not compile under a
  program `__USE_GNU`/`__USE_MISC` in c17 (they did not compile on next either).
- Review note 3: the reference was probed only in c17/gnu17. Under -std=c89/c99 or a `_POSIX_C_SOURCE` level, a
  program's `__USE_ISOC99`/`__USE_ISOC11`/`__USE_POSIX*` changes libniji's headers, and nobody has compared that with
  the reference. Cross-column nesting (features.h raises ISO C to 1999 at POSIX 2001) is not rendered.
- `__USE_FORTIFY_LEVEL 0` under -O2 -D_FORTIFY_SOURCE: not probed.

## Do not redo
- Run the probe and the regression script from ~/work/<story>. A job that names the role directory blocks
  `sync_role.sh` (rc 4).
- Run long tests through jobrun, never in the foreground over ssh.

## Gate state
- shiki: headers-use-macros-2-gate2 green (10 suites, 1025 tests), headers-use-macros-2-plants3 2 CAUGHT,
  headers-use-macros-2-regress3 (0 ok->fail of 39,852), headers-use-macros-2-static on the final head.
- Next step: none for this story; the open items above are a follow-up story.
