# PLANTS-REBUILD-ONLY-NEEDED: handoff (shift 3, in progress)

Branch `task/plants-rebuild-only-needed`, base `origin/next` c356487b9, code head 9ed00bce1 (pushed). Role build tree:
mei `~/w/s3` (synced, clean). No claim needed: so.rs and main.rs are untouched.

## Done (do not redo)

- Shift 1: survey of 30 plants files and the design (full table in git history of this file, commit 340c508ef).
- Shift 2: levers 1 and 2 (4f8c69583, 8ac94f651, 55361da38):
  - `xtask/src/plants/reach.rs` (new): lexer + module walk, `selected_tests_read(...)`; 4 unit tests.
  - `xtask/src/plants.rs`: `Judge { target, units, file }`; `judge_plants` judges each plant on the tree AND the tree
    with its mutant and prints `plants: <id>: products: --test <t>: ...`; `transcripts_read_none` (ldconfig
    transcript checks read no products).
  - `xtask/src/affected.rs`: `pub(crate)` on `files_under`, `filter_may_select`; `Repo::test_target_dirs`;
    `plants/reach.rs` in `XTASK_AUDITS`. `xtask/src/transcript/mod.rs`: `command_of`.
- Shift 3:
  - f721a7b36: gate red `affected::tests::the_xtask_targets_that_run_products_wait_for_the_products`: the gate's
    text scan (`product_unit_tests_at`: name after `#[test]`, segment holding `join("niji")`/`join("target/niji`)
    read an error string `"... #[test] fn of ..."` as a products unit test `of`. Reworded.
  - 7b0f50c8d: the reach fixture `root().join("niji")` made a plants::reach fn count as a products unit test, so
    `cargo test -p xtask --bin xtask plants::` was judged to read the products (plants-1: 11 of 11, 661 s). Now
    `PathBuf::from("target/niji/ld.so")`; plants-3: 0 of 11, 228 s.
  - a7613982f: each plant's msg names its catching test.
  - 14f65c145: transcript fixture `linked` lacked `namespace:` (never parsed; plant transcript-text-ignored
    survived in plants-2); fixed + parse asserted. Flake `a_busy_warm_copy_gives_a_cold_copy`: 30/160 runs failed
    (mei, 4 parallel loops, job plants-rebuild-only-needed-flake), cause: a child spawned by another test thread shares
    the lock's open file description until exec; bounded retry; 0/160 after (job ...-flake2). Team post #6.
  - 9ed00bce1: docs/plants.md paragraph "Narrowed to the selected tests".
  - Jobs on 9ed00bce1 (all mei): `plants-rebuild-only-needed-gate4` green (758 passed),
    `plants-rebuild-only-needed-plants3` 11/11 CAUGHT, `plants-rebuild-only-needed-precheck3` GREEN.
  - SUPERSEDED: gate (red, fixed f721a7b36), gate2/gate3/plants/plants2 (older heads), precheck/precheck2.
- RUNNING: `mei:plants-rebuild-only-needed-measure` (started 02:11Z; script `~/work/PLANTS-REBUILD-ONLY-NEEDED/measure.sh`,
  copy in scratch). Trees `/mnt/zram/claude/PLANTS-REBUILD-ONLY-NEEDED/trees/prb-nb` (c356487b9) and `prb-na`
  (9ed00bce1); 4 files (LDCONFIG-QUIET.plants, DSC-BINNMU, SYSINFO-NULL-EFAULT, LD-SYMBOL-VALIDATE-ONCE; the last
  is already in the base, so no merged tree); per tree prime, warm, cold. Summary rows:
  `/mnt/zram/claude/PLANTS-REBUILD-ONLY-NEEDED/measure.tsv` (tree, mode, file, rc, secs, dir); verdicts in each
  `m-<n>/` and the job log (`=== MEASURE` markers).

## Decisions in force

- Narrow only where today's whole-target rule says "uses"; final = today AND narrowed. Unsure => today's verdict.
- Decision record: D-X.190 reserved; write `records/decisions/D-X/D-X.190.toml` (plan/07-decisions/*.md are
  train-owned views, team post #5), with the measured minutes.

## Next steps (exact)

1. `ssh mei '~/bin/jobwait plants-rebuild-only-needed-measure'` until done; table of warm/cold seconds per file
   before/after, `plants: products:` lines, and every verdict must match before/after.
2. D-X.190 record (toml, tests = plants.rs/reach.rs test names); commit; sync; precheck `--jobs` `--head`.
3. Report json + hand-back; JOBS: mei:plants-rebuild-only-needed-gate4, mei:plants-rebuild-only-needed-plants3,
   mei:plants-rebuild-only-needed-measure. (A docs/record-only commit after 9ed00bce1 needs no new gate if
   `affected --list` selects nothing code; check it.)

## Shift-1 measurement summary (for the report)

Of the 30 last landed plants files, every "rebuilt with mutant" crate plant cost 190-560 s per plant, a tools/ plant
53-100 s; LDCONFIG-QUIET's 2 transcript plants and #215's reloc_quick plants read no products at all.
