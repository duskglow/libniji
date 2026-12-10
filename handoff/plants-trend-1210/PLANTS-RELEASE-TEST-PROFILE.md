# PLANTS-RELEASE-TEST-PROFILE: plants of release tests without fat LTO per mutant

Id: PLANTS-RELEASE-TEST-PROFILE
Kind: tooling
Priority: 80
Size: S
Host: shiki
Model: opus
Effort: medium
BUDGET: 80 calls / 150k
Premise: PLANTS-TREND-1210 (handoff/plants-trend-1210.md): from 12-08 to 12-10, four libm-series plants jobs (LIBM-POWL-ON-CORES, -2, -3, LIBM-LD-HEADS-ON-CORES; 13 plants each) ran `cargo test -p niji-math --release --lib -- ...`. Each took 37-42 min, 6.1 min per plant, 75 job-minutes a day. `[profile.release]` is `lto = "fat"`, `codegen-units = 1`, so every mutant recompiles and fat-links the test binary. The dev profile already builds niji-math at opt-level 2 with debug assertions.

## The change

0. Measure first (decision rule stated before measuring): on one libm-series plant, time a single-mutant rebuild plus
   the filtered tests under (a) `--release`, (b) the dev profile, and (c) a new profile that inherits release with
   `lto = false`, `codegen-units = 16` and `incremental = true`. Report CPU seconds (`/usr/bin/time`) and
   cargo's `Finished ... in` build time; wall goes only in a second column. Rule: take the
   cheapest option whose tests pass on the unmutated tree and still catch that story's committed plants (replay
   `handoff/LIBM-LD-HEADS-ON-CORES-plants.txt`; the LIBM-POWL-ON-CORES plants files are not on next). If (b) suffices, no new profile is needed.
1. Either name the profile in `docs/plants.md` ("a plant's command should not use `--release`; use `<profile>`"), or
   have `cargo xtask plants` print a WARN line when a plant command contains `--release`, with the measured cost.
   Smallest first: docs plus the warning.
2. Test: the warning is emitted for a `--release` command and not for others (plants.rs unit test), planted.

**Deliverable:** the measurement table (per-plant seconds a/b/c), the docs change and the warning, plants on the
warning, a D- row for the profile choice.
**JOBS:** gate, plants (label them `<story>-gate`, `<story>-plants`), and the step-0 measurement job.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
