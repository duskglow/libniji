# GATE-VARIANT-BUILD-OVERLAP: build feature-variant test binaries while the nextest tail runs

Id: GATE-VARIANT-BUILD-OVERLAP
Kind: tooling
Priority: 70
Size: M
Host: -
Model: opus
Effort: high
BUDGET: 60 tool calls / 160k
Premise: GATE-TREND-1209 measured that compile-heavy Full trains (the change touches workspace crates) are now
14 of 25 trains on 12-08 after 06:21 and 7 of 10 on 12-09, against 1 of 3 on 12-03. Their extra time is in serial
steps after nextest, rebuilding feature variants. Medians (heavy vs light): test-sets 133 vs 62–69 s (the
niji-boundary `ld` and `portable-scan` variants rebuild niji-boundary: 36 and 26 s; niji-native `dylib` 12 s;
niji-fuzz); tests-native-setup 66 vs 0 s; native-examples 81 vs 0 s; interposed-niji-boundary 82 vs 48 s. Meanwhile
the last ≈200–300 s of the nextest run has only a few long tests running, so most of 48 threads sit idle.
Measure first: the gain is an upper bound (≈3.5 min per heavy train) until measured.

## The change

1. Measure first (decision rule: go on only if the overlap saves ≥60 s median over 3 heavy runs): from one heavy
   train's log, time how long the nextest run has fewer than 8 tests running. That is the idle window.
2. In the xtask test driver, start `cargo test --no-run` for each test set's variant, plus the native setup and
   examples builds, as soon as the main nextest build finishes. Run them alongside the nextest run at low priority
   (nice) and a bounded job count. Each variant uses the same target directory it uses today, so artefacts are
   unchanged. The later steps then find their binaries built and only run them.
3. Report per-step and total wall/CPU on 3 heavy and 3 light runs before and after (light trains must not get
   slower).
4. Plants for the driver change: a variant whose prebuild fails must still fail the gate; a variant built with the
   wrong features must be rebuilt by its step (cargo freshness), shown by a plant.

## Proof that coverage is unchanged

The same test-set commands run the same binaries. Compare the per-set `N tests run` / `test result` lines and
the step list before and after.
