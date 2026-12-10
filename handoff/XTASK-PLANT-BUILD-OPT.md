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

## Not done / next

- Not measured end to end on a real plants file at opt-level 2 against 0. Only per-mutant build + tests were timed. This story's own plants
  job uses the rewrite (its command is a filtered `cargo test -p xtask`). Its log's `plants: xtask tests:` line
  and the baseline lines show which way each command ran.
- `cargo xtask affected --run` plants (the XRR kind) still build at o2; they run the gate's selection, so they keep
  the gate's profile.
