# CI-INSTR-COUNTED-PATH: handoff (final, shift 2)

Branch task/ci-instr-counted-path (from origin/next d50b54c59). Role mei:~/w/s2; proof dir keke:~/w/ci-instr-counted-path
(flag #9191, info). Head: the commit after this note. Decision: D-X.193 (records/decisions/D-X/D-X.193.toml).

## Done
- xtask/src/bench.rs: `--counters-only` runs the same checks as a timed run (`counted_failures`: empty table,
  instruction limits = INSTR-REGRESS, COUNT-SPREAD); `--time-only a,b` (implies --counters-only) times the named
  benches alone; `--niji-only` counts libniji only (G columns and ratios `-`; refused on a cycles CPU with a timed
  ratio_host row). Success line of a partly timed run still matches `^bench: all .* budgets met`.
- 4 unit tests (bench.rs mod tests), main.rs help, docs/benchmarks.md "The counted-only path", D-X.193.
- Plants handoff/CI-INSTR-COUNTED-PATH-plants.txt: 6 unit + 3 end-to-end (planted limit, planted start-up bound,
  libniji-only rows dropped), 9/9 CAUGHT (mei ci-instr-counted-path-plants1).
- Gate mei ci-instr-counted-path-gate2 green (756 tests; affected says "FULL: the train's" for xtask/src/main.rs,
  ran its bounded xtask set). gate1 superseded (static: a home path in this note, fixed).
- Proof keke ci-instr-counted-path-proof1 (one head, logs and counters.tsv copies in keke:~/work/ci-instr-counted-path/proof/):
  OLD `bench: all 145 budgets met`; NEW `bench: all checked budgets met: 12 timed rows (cbench_startup), 100 instruction
  limits; 133 rows of cbench_memref, cbench_hot not timed` + `COUNT-SPREAD ok: 112 rows`; no INSTR-REGRESS either side.
  step: bench/rounds 404.3 s -> 27.1 s; bench/counters 616.4 s -> 252.7 s. libniji instr/call: 180 rows both, 105
  identical, 74 differ by 0.1 (run noise), startup_kinstr_c (kernel instr, no limit) 1.9%.

## For the coordinator (ops/ci.py instr_cmd)
- old: `cargo xtask bench --counters --runs 1 --only <ci_instr_only>`
- new: `cargo xtask bench --counters-only --niji-only --runs 1 --only <ci_instr_only> --time-only cbench_startup`
- instr_verdict unchanged (`^bench: ` lines, INSTR-REGRESS, could not be checked). The new path also checks
  COUNT-SPREAD over counted limited rows without a budgets row (the existing --counters-only repeat test): 112 rows vs 100.

## Open
- #18: 20 instr_limits rows have no budgets.tsv row, never checked (not changed here).
- CI-INSTR-COUNT-ONE-PASS (#21) also edits docs/benchmarks.md (one sentence): possible textual merge, different paragraph.

## Next step
None: handed back COMPLETE.
