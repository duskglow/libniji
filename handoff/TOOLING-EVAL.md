# TOOLING-EVAL handoff (planning; done)

Branch `task/tooling-eval`. Deliverable: `handoff/tooling-eval/REPORT.md` (decision rules, measurements and a verdict
per candidate), briefs `handoff/tooling-eval/MUTANTS-IN-DIFF-ADVISORY.md` and `DYLINT-MEASURE-SITES.md`, and the lint
prototype `handoff/tooling-eval/measure_sites_lint.rs`. No production change.

## Verdicts
| candidate | verdict | why, in one line |
|---|---|---|
| cargo-mutants 27.1.0 | adopt beside the plants, off the gate | 1/7 hand plants exact; no product-level commands; 3.5-6x a plants job; finds survivors and hangs |
| Callgrind 3.22 / iai-callgrind 0.16.2 / gungraun 0.20.1 | reject (callgrind stays an ad-hoc profiler) | per call equal to hw; start-up +9..18% off; no kernel or fault counts; 70-125x slower |
| rust-code-analysis 0.0.25 | reject | 100/100 agreement with measure.py top rows, but one signal of eight and pre-1.0 |
| dylint (cargo-dylint 6.5.0) | adopt, replacing the measure-sites text scan | 499/519 agree, names 15 `?` macro sites, 15-42 s |
| jscpd 5.4.3 / PMD CPD 7.30.0 | reject | jscpd 27/30 only at 559 pairs; CPD OOM even at 12 GiB, lexer rejects 16 files |
| sccache 0.7.7 | reject | 24 of 435 compiles cacheable, 0 hits across paths |

## Jobs (keke, role r4)
JOBS (rc 0): tooling-eval-callgrind, tooling-eval-metrics, tooling-eval-rca, tooling-eval-clones, tooling-eval-dylint3,
tooling-eval-sccache-default, tooling-eval-sccache-noinc.
SUPERSEDED: tooling-eval-mutants (stopped by me, rc 124, after the so.rs shard's 11th mutant, for time; its outcomes
are the evidence), tooling-eval-dylint (my lint's build error), tooling-eval-dylint2 (driver metadata failure without
DYLINT_TOML), tooling-eval-sccache (killed by me: CARGO_INCREMENTAL=1 made sccache refuse). The three setup failures were rerun as above; the mutants run was not.
Raw outputs: keke `~/work/TOOLING-EVAL/out/`; scripts: chisato `~/w/.scratch/TOOLING-EVAL/bin/`.

## Open questions
* Versions and licences were not looked up online (the lookup command was refused; hand-back). Licences in the
  report are the projects' published ones from memory: a submitter should confirm before adopting.
* Why dylint's driver `cargo metadata` fails on our manifests without `DYLINT_TOML` (in DYLINT-MEASURE-SITES).
* The rest of the so.rs mutants shard (18 of 29 not run) and shards 1/3, 2/3: only needed if MUTANTS-IN-DIFF-ADVISORY
  wants the xtask replay as its proof.
* Zuul is out of scope (its own design analysis later, per the brief).

## Not to redo
The measurements above; the per-candidate setup notes (valgrind unpacks unprivileged via apt-get download + dpkg -x
and needs VALGRIND_LIB; sccache must not be given CARGO_INCREMENTAL=1; PMD needs far more than 12 GiB on our Rust).

## Next step
Coordinator: decide whether to queue DYLINT-MEASURE-SITES (stacks on PRECHECK-WASTE-CHECKS-2) and
MUTANTS-IN-DIFF-ADVISORY; tell CODE-HEALTH-TOOL that rust-code-analysis confirmed measure.py's top function rows
(informational, no change needed).
