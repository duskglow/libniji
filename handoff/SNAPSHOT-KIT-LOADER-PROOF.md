# SNAPSHOT-KIT-LOADER-PROOF: the snapshot start-up rows prove libniji's loader; the wl_kits.sh call has a self-test

Branch `task/snapshot-kit-loader-proof` (from origin/next abb561da1). Code final at 8f95ae1f5; later commits are
handoff/ only. Decisions in force: none new (lab tooling; no D-row). Coordinator ruling #10351: keep the steps.toml
rule below; the next RELEASE-SNAPSHOT brief carries the kit change.

## (a) The snapshot kit: `execcount --loader` (chosen over a separate `loader_proof` run)

Why execcount: the kit copies `tools/snapshot/kit/execcount.c` alone (no second file to adopt); the proof starts the
program exactly as the counted runs do (descriptor 9, execveat, argv {"prog"}, the row's LD_LIBRARY_PATH), so the start
it proves is the start it counts; and one invocation names the program once. Cost: about 100 lines that repeat the
check in `validation/loader_proof.c` (each has its own tests and plants).

* `execcount [--loader LDSO] LIBPATH RUNS PROG`; `execcount --pair RUNS [--loader-a LDSO] [--loader-b LDSO] ...`.
  The old forms parse as before.
* Before any counted run: one traced start, stopped after the exec. The object at AT_BASE must carry LDSO's GNU build id
  (read from the child's memory), and RIP must be its entry. Otherwise exit 7, `execcount: refused: ...: nothing
  counted`, no stdout. A static program or an LDSO without a build id is also refused (7).
* Proved: `execcount: loader proved: PROG is started by LDSO (build id ...)` on **stderr**. Stdout is unchanged. The
  proof is a separate, uncounted process, so **no recorded COUNT row changes**.
* `tools/snapshot/steps.toml`: startup-zen1 (blocking), startup215-zen1, startup-skl and startup215-skl now pass only
  with `loader-proved >= 1`. The extract counts `^execcount: loader proved: ` lines in the job log.

### The off-tree kit change the next snapshot must make (it is not in this branch; until it is made those steps fail)
1. Copy `tools/snapshot/kit/execcount.c` from the role tree into `{kit}/startup/execcount.c`. Skipping this keeps the
   old counter, which has no `--loader` option and fails with rc 2.
2. In `startup.sh` and `startup215.sh`, every libniji dynamic row's call becomes
   `execcount --loader <that row's products>/ld-linux-x86-64.so.2 LIBPATH RUNS PROG` (pairs: `--loader-a`/`--loader-b`
   on the libniji sides). glibc rows may pass `--loader /lib64/ld-linux-x86-64.so.2`.
3. Keep execcount's stderr in the job log; do not send it to /dev/null. A refusal (rc 7) must fail the script.
4. Expect no COUNT difference from this change. The COUNT-ENV-LENGTH difference is separate: it appears only if the kit
   still had the pre-COUNT-ENV-LENGTH counter, and it is recorded under that story.

## (b) The wl_kits.sh call site
`validation/loader_proof_test.sh` section 5 runs the real `wl_kits.sh` beside stand-ins. The stand-ins are its sourced
files, wl_prep, wl_kits.py, a perf and strace that log each call, and a kit and products under a temporary WL.
* Products whose ld.so is another object: rc 1, the refusal names the program, and nothing is measured.
* Products whose ld.so is the host loader: rc 0, and the run reaches `wl_kits: exit 0`.

`affected.rs`: `wl_kits.sh` moves from VALIDATION_UNCOVERED to VALIDATION_COVERED (-> loader_proof_test.sh).

## Tests and plants
* New test `execcount_loader_proof_refuses_another_loader` (`xtask/tests/snapshot_validate.rs`). It checks:
  * a host program is refused under libniji's ld.so, or a stand-in object when target/niji is absent: single form and
    each pair side;
  * static programs and an LDSO without a build id are refused;
  * proved runs keep stdout to one line per side.
* Plants: `validation/loader_proof.plants`, 3 new and 5 old.
  * New: `execcount-compare-skipped` (the kit row pointed at the host loader is accepted), `execcount-proof-not-run`,
    and `wl-kits-proof-call-removed`.
  * plants-1 (0c238ef77): 8 of 8 CAUGHT. plants-2 (8f95ae1f5): 8 of 8 CAUGHT.

## Jobs (mei, role s2)
* `snapshot-kit-loader-proof-gate-1` (0c238ef77): red, clippy only (`to_owned` is disallowed, S8). Fixed in 8f95ae1f5.
* `snapshot-kit-loader-proof-plants-1` (0c238ef77): 8/8 CAUGHT.
* `snapshot-kit-loader-proof-gate-2`, `snapshot-kit-loader-proof-plants-2` (8f95ae1f5): the final jobs, both green (gate: clippy, products, xtask tests, static, loader_proof_test.sh; plants 8/8 CAUGHT).

## Not covered / not redone
* startup-pair (static only), kstart/rstart (kernel counts) and hot_text_products are unchanged, as MEASURE-LOADER-PROOF
  described them.
* Do not redo the choice between execcount and loader_proof (above).

## Exact next step
Land. The next RELEASE-SNAPSHOT run makes the kit change above in its startup step.
