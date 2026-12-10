# XTASK-PLANT-BUILD-OPT: a cheaper xtask test build per mutant (D-X.212)

Branch `task/xtask-plant-build-opt`; the head is in the hand-back. Premise PLANTS-TREND-1210 checked: on shiki
(12-CPU slot) the opt-level 2 xtask test build is 31-96 s of each measured plant and the filtered tests 0.1-3 s.

## Step 0: measurement (job `xtask-plant-build-opt-measure`, shiki, 12 CPUs, shared host)

Six mutants: three from handoff/SELECT-CORE-SUPPORT-HELPER-plants.txt (affected.rs: unused-fallback, drop-users,
no-collect, with their filtered command), and three from handoff/XTASK-RECORD-READERS-plants.txt (a panicking test in
records/mod.rs, compat_ids.rs, trace.rs). The XRR plants run through `cargo xtask affected --run`, so they were timed
as `cargo test -p xtask --bin xtask -- <module>::tests`. Each mutant was built (`--no-run`) and then tested under every config, with
the config order rotated per mutant. Each config's build of the unmutated tree came first (warm, not counted). Overrides
are given as `cargo --config 'profile.dev.package.xtask.<key>=<v>'`. Wall and CPU (rusage) are in seconds.

| config | median build wall | median build CPU | median test wall | median total wall | median total CPU | wall vs o2 | CPU vs o2 |
|---|---|---|---|---|---|---|---|
| o2 (today) | 54.8 | 226.3 | 0.8 | 56.0 | 226.4 | +0% | +0% |
| o1 | 35.1 | 95.8 | 1.5 | 35.9 | 97.3 | -36% | -57% |
| **o0** | 16.6 | 17.4 | 3.6 | **20.4** | **19.4** | **-64%** | **-91%** |
| o2 + cgu 256 | 47.0 | 225.9 | 1.1 | 48.6 | 226.1 | -13% | -0% |
| o1 + cgu 256 | 45.4 | 126.1 | 2.2 | 49.5 | 128.2 | -12% | -43% |
| o0 + cgu 256 | 17.0 | 19.7 | 5.8 | 27.0 | 23.1 | -52% | -90% |

Per mutant (total wall / total CPU):

| mutant | o2 | o1 | o0 | o2-cgu256 | o1-cgu256 | o0-cgu256 |
|---|---|---|---|---|---|---|
| sc-unused-fallback | 37.5 / 72.7 | 33.0 / 62.4 | 17.8 / 18.0 | 38.7 / 72.4 | 47.4 / 70.1 | 24.7 / 26.0 |
| sc-drop-users | 72.1 / 249.7 | 55.8 / 287.7 | 39.9 / 46.2 | 58.5 / 303.3 | 55.8 / 272.9 | 35.1 / 40.8 |
| sc-no-collect | 82.7 / 351.7 | 79.4 / 289.9 | 27.8 / 25.2 | 98.9 / 299.5 | 90.9 / 304.5 | 29.4 / 32.8 |
| xrr-records | 30.9 / 157.4 | 38.8 / 132.2 | 18.7 / 15.1 | 60.4 / 225.1 | 51.7 / 186.4 | 17.6 / 20.3 |
| xrr-compat-ids | 71.3 / 228.8 | 31.3 / 38.0 | 22.1 / 20.9 | 38.7 / 227.0 | 25.5 / 28.9 | 30.9 / 17.1 |
| xrr-trace | 40.7 / 224.0 | 31.8 / 37.8 | 13.7 / 17.4 | 33.4 / 221.4 | 29.7 / 39.9 | 15.3 / 19.4 |

Every mutant was caught under every config. Decision rule (lowest median build + tests, needs a win of at least 25%): **opt-level 0**.
`codegen-units = 256` is already what an incremental dev build uses, and the numbers show no gain at any level.

## Guard (job `xtask-plant-build-opt-pertest`): why the rewrite is per command, not blanket

The whole bin unit-test suite took 749.6 s and 1054.6 s wall in two runs at o0, against 474.3 s and 356.4 s at o2. Single tests:
affected::tests::csys_falls_back_to_full_when_unsure took 739 s at o0 against 98.6 s at o2, and
layout_manifest_names_select_the_layout_check took 525 s. Both pass the 600 s plant limit, or come close, so a blanket o0 would report
surviving mutants as "caught by timeout". Header tests barely change. So the run first tries each eligible
command's baseline at o0 (limit 150 s). It keeps o0 when that baseline passes with libtest `finished in` summed
<= 20 s. Otherwise the command runs as written. Break-even: the build saves about 35 s wall per mutant, and the worst
slowdown (7.5x) on 20 s of o0 tests costs about 17 s.

Eligible: one simple command `cargo test -p xtask` with a test-name filter, or only `--test` targets. A whole unit-test run (224
plant lines in handoff/ are `cargo test -p xtask --bin xtask`, many of them with a filter after it), several
commands, another package and `cargo xtask ...` run as written.

Cost: the unoptimised build adds its own artefacts to each warm copy, about 0.6 GB of incremental data plus an 18-20 MB
test binary (zram). The workspace profile and the gate are unchanged.

## XTASK-PLANT-BUILD-OPT-2 (continuation, head in the hand-back; code unchanged since 3c8cc7750)

**The CI red (train 1181, 3e465d159: `cbench_startup/startup_instr_c` 2249 > 2237) is not this branch.** This branch
changes only xtask/src/plants.rs, docs/plants.md and records. Each of the four CI instr runs on keke since 06:08
(da643d3db, cf75bf1f5, 3e465d159, 6ec8deb9e; trains 1179-1182) counts exactly 2249. All four trains carry the
same library change set (crates/boundary/src/heap.rs, runtime.rs, crates/rt/src/heap.rs, D-3.33:
HEAP-RELEASE-EMPTY-2, the only library-changing branch, which CI carries forward each time with "no failure
attributed"). Train cf75bf1f5 carried that set plus tools/snapshot/test_validate.py and no xtask change, and it was
red with 2249 too. The 611a2680a trains without it (02:17-05:27) passed. Flagged #10164 (challenge). The code is
re-proved here unchanged, so the branch can go back to CI as it is.

Step 0 on the inherited head (job `xtask-plant-build-opt-2-static`, shiki): clippy and static clean.
Gate `xtask-plant-build-opt-2-gate` (Direct tier) rc 0. Plants `xtask-plant-build-opt-2-plants`: 9 of 9 CAUGHT (130 s).

**End to end on a real plants file** (job `xtask-plant-build-opt-2-ab`, shiki, 12-CPU slot, shared host). The input was
SELECT-CORE-SUPPORT-HELPER's 4 plants of xtask/src/affected.rs, filtered `cargo test -p xtask`, with 2 copies
(auto). Two configs:
- o0: the file as written, so the D-X.212 rewrite applies. Its unoptimised baseline was kept: filtered tests 13.0-13.3 s, under the 20 s limit.
- o2: the same commands spelled `cargo --config profile.dev.package.xtask.opt-level=2 test ...`, which is the
  workspace's own level and runs as written (the behaviour before D-X.212).

The order alternated o2, o0, o2, o0, and every run had a new `--dir`. Times come from /usr/bin/time over the whole
`cargo xtask plants`, which includes the warm copy, the baselines and the plants.

| config | run 1 wall / CPU s | run 2 wall / CPU s | median wall | median CPU | all caught |
|---|---|---|---|---|---|
| o2 (before) | 520.2 / 2670.4 | 445.5 / 2045.4 | 482.8 | 2357.9 | 4/4, 4/4 |
| **o0 (D-X.212)** | 74.0 / 155.5 | 74.7 / 155.0 | **74.4** | **155.2** | 4/4, 4/4 |

So the whole plants job takes -85% wall and -93% CPU. The o2 numbers match the original SELECT-CORE-SUPPORT-HELPER plants job
(443.6 s wall, 1824 CPU s). The premise's 143 job-minutes a day should fall to roughly 25-30, assuming the same
mix and that most xtask plant commands are eligible. That is an estimate and was not measured.

## Not done / next

- Nothing left in this story's scope. `cargo xtask affected --run` plants (the XRR kind) still build at o2. They run
  the gate's selection, so they keep the gate's profile. Whether they should also get o0 is a separate story with
  its own measurement: their selection can include long tests, which run up to 7x slower unoptimised.
- If the filtered tests of a common plants file drift near the 20 s limit (13 s here), the command falls back
  to o2. Its baseline line then says `xtask's tests unoptimised not kept (<why>)`, which is where to look when an xtask plants job is slow.

## XTASK-PLANT-BUILD-OPT-3 (continuation: the merge with next; head in the hand-back)

Why this run: CI could not merge next into the branch (conflict in xtask/src/plants.rs). Next had replaced the plant's
single `run_logged` with `run_watched` (SO-MUTANT-PRODUCTS: watch the command for reads of products a partial rebuild
left; if it read one, rebuild in full and run the command again). This branch ran the command its baseline kept
unoptimised (D-X.212).

- Step 0 on the inherited head (job `xtask-plant-build-opt-3-static`, shiki): clippy and static rc 0.
- Merge commit: next's watched run and full-rebuild rerun are kept, and both get the command the baseline chose
  (`cmd`). `run_watched` now takes the plant id and the command instead of the `Plant`, so it cannot fall back to
  `p.cmd` by accident.
- New test `an_unoptimised_command_that_reads_a_left_product_runs_again_unoptimised` (in plants.rs, beside the two it
  combines). A kept-unoptimised xtask test command reads a product its partial rebuild left. The test checks that the
  rerun happened (`.so-full.log`) and that the rerun's log shows opt-level 0. Where no unprivileged fanotify watcher
  is available it skips with a message, like the existing partial-rebuild test. The existing toy-crate test already
  covers the watched run, because an unwatched `run_watched` runs `cmd`.
- Plants: two new ones (watched-as-written, rerun-as-written) plus the 9 earlier ones; job
  `xtask-plant-build-opt-3-plants`: 11 of 11 CAUGHT (443 s).
- Precheck on the role: GREEN (35 checks). Gate `xtask-plant-build-opt-3-gate` (direct tier): rc 0.

Not done / next: nothing in this story's scope. The two follow-ups above (an `affected --run` plant at o0, and
the 20 s fallback limit) still hold. Do not redo the measurements or the merge.
