# XTASK-PLANT-BUILD-OPT: a cheaper xtask test build per mutant

Id: XTASK-PLANT-BUILD-OPT
Kind: tooling
Priority: 80
Size: S
Host: shiki
Model: opus
Effort: high
BUDGET: 100 calls / 180k
Premise: PLANTS-TREND-1210 (handoff/plants-trend-1210.md): plants whose command is `cargo test -p xtask ...` took 143 job-minutes a day on 12-08..10 (27 jobs, 2.2 min per plant). In the surviving per-plant logs the xtask test build is 90-99 s of a 104-108 s plant (SELECT-CORE-SUPPORT-HELPER, shiki, 12 CPUs). `[profile.dev.package.xtask]` is opt-level 2 (GATE-TIME 10-11: a whole-tree test took 149 s unoptimised against 15 s at 2; the test build then went from 7 s to 15 s). A plant runs a filtered set of tests, so build time dominates.

## The change

0. Measure first. Decision rule: choose the setting with the lowest median (build + filtered tests) over 3 mutants of
   `xtask/src/affected.rs` and 3 of another xtask module, from `handoff/SELECT-CORE-SUPPORT-HELPER-plants.txt` and
   `handoff/XTASK-RECORD-READERS-plants.txt`. Candidates: opt-level 2 (today), 1, 0, and each with
   `codegen-units = 256`. Apply them with `cargo --config 'profile.dev.package.xtask.opt-level=N'` so the gate's
   profile does not change. Report CPU seconds and wall.
1. If a candidate wins by 25% or more, `cargo xtask plants` sets it for plant commands that build xtask's tests
   (`cargo test -p xtask`). Each copy keeps its own target directory, so the gate's cache is untouched. The run says so
   in one line, and `docs/plants.md` documents it. Otherwise record the negative result in the saturation register
   and stop.
2. Test the command rewrite (or the env/config it sets) in plants.rs, and plant it.

**Deliverable:** measurement table, the change or the recorded negative result, D- row, plants.
**JOBS:** gate, plants, and the measurement job.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
