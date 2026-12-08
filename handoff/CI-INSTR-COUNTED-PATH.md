# CI-INSTR-COUNTED-PATH: handoff (shift 1 -> shift 2)

Branch task/ci-instr-counted-path (from origin/next d50b54c59). Role mei:~/w/s2 (Xeon 8151). Head: the WIP commit
after this note. Brief: state/briefs/CI-INSTR-COUNTED-PATH.md; source briefs handoff/CI-GATE-TREND-CAUSE/CI-INSTR-NO-ROUNDS.md,
CI-INSTR-NIJI-ONLY-COUNTS.md; report docs/plans/CI-GATE-TREND-CAUSE.md section 5.

## Done (shift 1)
- Team: claim #17 (bench.rs run()/count_rows; no bench/c change), finding #18 (20 instr_limits rows have no
  budgets.tsv row, so no gate checks them; NOT changed here, INFORMATIONAL in the hand-back). Flag #9191 (info):
  proof on keke in a story-named dir `~/w/ci-instr-counted-path` (sync_role.sh --story ... keke ci-instr-counted-path),
  gate + plants on mei. Check for a COORDINATOR NOTE answer.
- xtask/src/bench.rs: `--time-only a,b` (implies --counters-only), `--niji-only`; the --counters-only early return is
  gone: one flow. New fns before run(): timed_benches, HostLimits, Judged, judge_rows (the old rows loop, skips
  untimed benches), CountCheck, CountVerdict, counted_failures (check_counted + instr limits + COUNT-SPREAD; with
  --counters-only spread also over counted rows w/o budget row = old repeat-test behaviour), met_line (old line when
  all timed; else `bench: all checked budgets met: N timed rows (..), M instruction limits; K rows of .. not timed`,
  matches ci.py `^bench: all .* budgets met`). counted_table/count_rows take niji_only (no host build/run, G cols `-`).
  Counted-only run with nothing timed does NOT rewrite ratio_host.tsv/rounds.tsv/bench_times.tsv. Counted-run failure
  under --counters-only is a failure. niji-only + cycles CPU + timed ratio_host row = refused.
- 4 tests in bench.rs mod tests (a_counted_only_run_checks_the_instruction_limits, time_only_times_the_named_benches_alone,
  a_timed_start_up_row_over_its_bound_fails_and_untimed_rows_are_not_judged, the_success_line_names_what_a_partly_timed_run_checked).
  NOT YET COMPILED (job unit1 compiled the code before the tests: clippy clean, 45 bench tests ok).
- main.rs help text, docs/benchmarks.md paragraph "The counted-only path".
- handoff/CI-INSTR-COUNTED-PATH-plants.txt: 6 unit-test plants.
- Decision id reserved: D-X.193 (records/decisions/D-X/D-X.193.toml, NOT written yet; shape as D-X.159.toml:
  id, section="x", status, story, date, tests=[...], body).

## Next steps (shift 2)
1. Sync to mei (`bash ~/src/liella-ops/tools/sync_role.sh --story CI-INSTR-COUNTED-PATH --base origin/next <wt> mei s2`);
   rerun job script ~/work/ci-instr-counted-path/unit.sh (scratch copy /home/claude/w/.scratch/CI-INSTR-COUNTED-PATH/unit.sh)
   as `ci-instr-counted-path-unit2`; fix the new tests.
2. Add e2e plants (same plants file) run on mei: (a) instr_limits.tsv: add a `*` line limiting a cbench_startup row
   (e.g. startup_instr_c) to 1 -> cmd `cargo xtask bench --counters-only --niji-only --runs 1 --only cbench_startup --time-only cbench_startup`
   msg:INSTR-REGRESS; (b) budgets.tsv: a cbench_startup max_ns bound -> 1, same cmd, msg:ns exceeds; (c) bench.rs
   `.or(niji_only.then_some(&uncounted))` dropped -> same cmd, msg:counters table is empty|no counted instruction value.
3. Proof job on keke (script, one jobrun job, label ci-instr-counted-path-proof1): in ~/w/ci-instr-counted-path run
   OLD `cargo xtask bench --counters --runs 1 --only cbench_memref,cbench_hot,cbench_startup` then NEW
   `cargo xtask bench --counters-only --niji-only --runs 1 --only cbench_memref,cbench_hot,cbench_startup --time-only cbench_startup`;
   compare: verdict lines, INSTR-REGRESS none, every `step:` line, libniji instr per row (counters.tsv copies after each).
   Expected: rounds 410 s -> ~14 s, counters 625 s -> ~240 s.
4. D-X.193 record (+ tests list), commit; precheck --jobs; gate (`cargo xtask affected --run`) + plants on mei;
   handback-check; report json. Hand-back names the ci.py `instr_cmd` change:
   old step: `cargo xtask bench --counters --runs 1 --only <ci_instr_only>`;
   new: `cargo xtask bench --counters-only --niji-only --runs 1 --only <ci_instr_only> --time-only cbench_startup`.
   ci.py instr_verdict needs no change (still `^bench: ` lines, INSTR-REGRESS, could not be checked).

## Not to redo
- The CI-instr shape and costs: docs/plans/CI-GATE-TREND-CAUSE.md. Startup bench rows: 8 max_ns + 4 ratio_host;
  4 cbench_startup instr limits (EPYC only). Heredocs are hook-blocked: write files to the scratch dir.
