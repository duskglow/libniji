# EBC-PHASE-ATTRIBUTE-3: the CI conflict of EBC-PHASE-ATTRIBUTE-2 (merge of next 4cc39ea72)

Branch `task/ebc-phase-attribute-3` (continues `task/ebc-phase-attribute-2`; next merged at 4cc39ea72). Head: see the
hand-back. The chain's record: handoff/EBC-PHASE-ATTRIBUTE.md, handoff/EBC-PHASE-ATTRIBUTE-2.md (do not redo).

## What next changed under the branch, and where it went
Next edited the list this branch deletes (D-X.231 STATIC-DATA-BIN-ROOM, D-X.235 STATIC-DATA-BIN-ROOM-2..5). Each
change is now a phase declaration, so the placed set equals next's list (checked by name, module and cluster,
script cross.py in the scratch directory; 132 entries):
- `startup(fork)` = next's `cluster fork`: fork::USED, FIRST, ATFORK_LOCK, spawn::POPEN_LOCK, SHELL_LOCK (now
  `fork::ResetLock`, initialised, so no `zeroed`), thread::RECYCLE, setxid::SERIAL, process::ENV_LOCK,
  time_compat::LOCK. Rank 5 (after `thread`), where next's list put the cluster.
- 41 statics next dropped from the list have no phase: aio (14), gai_async (5), mqueue (3), stacks (7), timer (6),
  spawn::SHELL_SAVED/SHELL_USERS, thread::CACHE/CACHE_BYTES/DEAD, log_compat::GLOBAL.
- locale::PERM_* moved from `startup(locale)` to `first_use(setlocale)`.
- D-X.231's reason column: the mandatory start group is the reason (phase_of refuses a start tag without one;
  phase.rs says so). Next's list-parser code and tests in coldbss.rs fall away with the parser. D-X.243's record
  says this; D-X.231's record now names the phase test.
- xtask/src/so.rs was split on next (so/archive.rs, so/libc_so.rs): the startup-state.tsv report and the
  root-less `move_relocated_data` call were carried there.
- Wording that still named the list: hot_text_products (fork bounds comment, the `.lbss` message) and
  hot_text_bounds.tsv's FORK_MT comment.

## Jobs (shiki, final code; the head after them adds only handoff files)
- ebc-phase-attribute-3-gate: green, 39 suites, 14784 passed, 0 failed; conformance 167 passed.
- ebc-phase-attribute-3-plants: env-lock-unplaced, perm-unplaced CAUGHT (handoff/EBC-PHASE-ATTRIBUTE-3-plants.txt);
  its fork-group-first-use was refused by the build's STARTUP-DATA-DECLARED check (WARN-NO-MSG), replaced by
  ebc-phase-attribute-3-plants2: fork-group-tier-end CAUGHT (forkmt child 8 / parent 5 against =7 / =4, D-X.235's
  own numbers for that place).
- ebc-phase-attribute-3-counts (full profile, the judged one; next 4cc39ea72 against head, separate copies):
  startup-pair, fixed layout (judged): c 2087/2087, printf 59759/59759, setloc 55470/55470, wctype 55948/55948 (+0
  each); kinstr -424. The randomised table (never judged, D-X.228) shows wctype +10 by median.
  `.data1`/`.lbss` objects of libc.a: the same objects; base also lists 11 `__niji_split.*` aliases (D-X.242's
  hidden globals for cross-member references to FEATURES.1-3, MEMO.1-2, DOMAIN.1, ALIASES.1-2, LANGUAGE.1-3) that
  head does not need: in head those references reach the parts another way. Not a placement difference.
  hot_text_products COUNT rows: 20 on each side, all page-fault rows equal; one row differs: dynamic empty main
  117760 -> 117822 user instructions (+62, 0.05%).
- ebc-phase-attribute-3-dyncheck: that +62 is deterministic (3 runs per side, identical); libc.so.6 has the same
  relocations (1635) and dynamic symbols (2830), 440 bytes larger. Cause not found in this leg (RULING asked).

## Open (not this leg's)
- Health notes (D-X.233, precheck "note"): policy.rs `unsafe_audit` 144 -> 150 lines (the branch's `placement`
  check, from leg 1) and stdio_compat.rs 2170 -> 2174 code lines (phase wrappers). A follow-up could fold the
  placement check into `raw_link_section` so `unsafe_audit` does not grow.
- Fast-profile counts are still not judged (rulings #11213, #11289).
- Dynamic empty main +62 user instructions (full profile, deterministic). Next step if a ruling asks for it: build
  head's libc.so.6 with base's ld.so (and the reverse) to see which side holds the +62, then diff the dynamic start
  path's executed functions (a perf counter per function, not wall time).

## Next step
Land when the train passes, unless the ruling on the +62 asks for its cause first.
