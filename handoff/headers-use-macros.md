# HEADERS-USE-MACROS handoff (libniji#40)

Branch `task/headers-use-macros`; head: see the report json. Role mei:~/w/s1.

## Done
- `xtask/src/headers/cond.rs`: `USE_NAMES` maps each level threshold that has a reference `__USE_*` name to that name;
  `Lit::render` tests the name (`defined __USE_XOPEN`) instead of the level. features.h defines each name exactly when
  its level holds (unit test `use_names_follow_features_levels`), so headers without a program define are unchanged in
  meaning. libc-include regenerated (104 headers, gates only).
- `spec/tools/use_macro_probe.py`: black-box probe (exit status and error lines only) of what a program's own
  `#define __USE_X` after <features.h> adds or removes per header, modes -std=c17 and -std=gnu17.
  Reference output: `spec/abi/use-macro-effects.tsv` (30,432 rows).
- `spec/tools/header_checks/features.d/10-program-use.py`: one unit per (macro, mode, header) for the names consumer
  source defines, plus the #40 ipmitool order. Skips `headers/use-macro-known.tsv` (4,023 measured differences, 28
  whole headers).
- D-X.1003, release note `docs/release-notes.d/HEADERS-USE-MACROS.md`.

## Decisions in force
D-X.1003 (per-name list there). `__USE_FILE_OFFSET64` stays a level; `__USE_EXTERN_INLINES` is not followed (`ARGP_EI`).

## Open (follow-up story)
- Known differences: `__USE_GNU` and `__USE_MISC` under -std=c17 (e.g. `CHAR_WIDTH` and the other `*_WIDTH` names,
  `timeradd` in lastlog.h), pthread typedefs under `__USE_UNIX98` (missing) and `__USE_XOPEN2K` (extra), and the
  libniji-only extras (not in the check: the table lists what the reference changes). 28 headers stop compiling in
  libniji under a program `__USE_GNU`/`__USE_MISC` in -std=c17 where the reference's compile (signal.h, resolv.h,
  arpa/nameser.h, ...); these predate this change (seen with the old headers too).
- `__USE_FORTIFY_LEVEL 0` under -O2 -D_FORTIFY_SOURCE: not probed.
- To recompute: on the reference host run use_macro_probe.py (about 19 min, 40 jobs) and again with
  `--include libc-include`, then compare (rows in the reference not in libniji, by EVIDENCE name).

## Gate state (exact next step)
- headers-use-macros-gate (mei, on d9aee5534) was red: (1) the check's `+` lines named deprecated functions
  (-Werror=deprecated-declarations; also the cause of the s12 shard failures, which run every header_check unit):
  fixed in the next commit with a pragma; (2) `cargo xtask static` FAIL, reason not yet read: run
  `cargo xtask static` on the role and fix what it names (likely the new spec/abi table or tool needs a provenance
  or traceability row). Then rerun the direct gate and the plant (plants file: handoff/HEADERS-USE-MACROS-plants.txt).
- headers-use-macros-plants (mei): plant CAUGHT, baseline ok.

## Do not redo
- Running the probe from the role directory blocks `sync_role.sh` (rc 4); run it from a copy under ~/work/<story>.
- A sync overwrites the role's regenerated libc-include with the worktree's: copy the generated tree back first.
