# MUTANTS-IN-DIFF-ADVISORY: cargo-mutants on a story's Rust diff, a survivors report beside the plants

Branch `task/mutants-in-diff-advisory`. Head: see the hand-back. Role keke r1.

## What landed

* `cargo xtask mutants --dir <new> [--base origin/next] [--diff <file>] [--shard k/n] [--timeout 600] [--warm <dir>|--cold] [--list]`
  (`xtask/src/plants/mutants.rs`). It keeps the diff's sections for `crates/<c>/src/**.rs` and `xtask/src/**.rs` files
  that exist and are not generated (`health::is_generated`, now shared: a marker in the header, not in the body, since
  `so.rs` writes markers in its body) and names each dropped file. Per crate it runs `cargo mutants --in-diff
  --in-place` with `--test-package`/test args from `affected::mutant_tests`: the direct tier's selection for the
  crate's files, less what reads the products (`first_pass_split`, `xtask_test_split`); each left-out target is
  printed. MISSED and TIMEOUT mutants go to `<dir>/survivors.txt` (`MISSED file:line operator | answer:`); survivors
  exit 0, a failed baseline or cargo-mutants 2, refused input 3. cargo-mutants 27.1.0 is checked (`--version`).
* The copy: the plants' warm take/fit/sync and cold rsync + source-path check moved from `plants::run_copy` into
  `plants/copies.rs` (`take_synced_warm`, `fill_and_check`); plants and mutants both call them (same lines printed).
* Why under `plants/`: `plants` is an audit module that must stay a leaf (`audit_modules_are_leaves`); the command is
  the plants' companion, so it is a submodule, not a tool module of its own.
* Docs: docs/plants.md "Generated mutants" (when a plants line equal to a CAUGHT generated mutant may be dropped; the
  shard rule), docs/toolchain.md pin row, D-X.248. Host tool list: keke's `~/logs/tool-installs.tsv` already records
  `cargo-mutants 27.1.0` (2026-10-24); other hosts do not have it (not needed: the command runs on a build role).

## Decisions in force

* Test set = the direct tier's, products readers left out. For unwind.rs that is exactly TOOLING-EVAL's command
  (`-p niji-rt --lib --test unwind`; niji-boundary's unit tests and 4 niji-products targets left out). For an xtask
  file it is xtask's whole no-products suite (`--bins` + no-products `--test`s, `--skip` of products unit tests),
  which is much larger than TOOLING-EVAL's 2 filtered tests: about 15 min a mutant instead of about 3.5.
* Default: no shard. `--list` over the last 20 landed stories (merges on next before 7b6d2881b inclusive): 9 had no
  mutant; the rest 3, 4, 8, 12, 21, 40, 66, 85, 182, 478, 5385 (a file move). Median 3.5, 15 of 20 at 40 or fewer.
  `--list` took 1.7 to 31.8 s. Above about 30 mutants: `--shard k/ceil(n/30)`.
* The role has no git history: pass `--diff` there (the sync writes only `-U0` diffs of xtask/ and crates/abi/).

## Replays (jobs `mutants-in-diff-advisory-replay-unwind`, `-replay-so`, keke; trees = `git archive` of the merge, full merge diff)

* UNWIND-EXIT-COST-2 (eb9172d70): the full merge diff (7 files) filters to `crates/rt/src/unwind.rs`; 42 mutants; 31 caught, 2 missed, 2 timeout, 7 unviable, each set line for line identical to TOOLING-EVAL's `mutants.out` (missed 360 `<` to `<=` in `Object::scan`, 398 match guard to false in `cie_kept`; timeout 662, 663 in `last_at_or_below`). Wall 4,654 s (77.6 min) cold, against TOOLING-EVAL's 4,634 s; its plants jobs took 766 s (mei) and 1,310 s (keke).
* CI-INSTR-REBUILDS (194586919): 6 files filter to `xtask/src/so.rs`; 85 mutants; `--shard 0/8` (slice sharding) is exactly the 11 TOOLING-EVAL ran. At hand-back 7 of 11 were done, all CAUGHT and all in TOOLING-EVAL's caught set (it caught all 11). The job is still running and is named in PENDING JOBS; read `~/logs/mutants-in-diff-advisory-replay-so.log` (`# xtask:` line) and compare `<dir>/xtask/mutants.out/caught.txt` with `~/work/TOOLING-EVAL/out/mutants/so-run/mutants.out/caught.txt`. Per mutant about 12 to 15 min: the direct tier's xtask test set is the whole no-products suite, against TOOLING-EVAL's 2 filtered tests.

## Open questions / next step

* RULING (recommend yes): have `sync_role.sh` write a `.changed.rust` full diff of `crates/*/src` and `xtask/src`, so
  `cargo xtask mutants` needs no `--diff` in a role. That is an ops change, not this branch's.
* No plants line was retired: no plants file line in next was checked against a CAUGHT report here.
* Do not redo: the copy lift, the leaf rule, the generated-marker rule (header only).
