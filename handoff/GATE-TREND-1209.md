# GATE-TREND-1209 handoff

Branch: task/gate-trend-1209 (from origin/next 419a9314d). Planning only: docs/plans/GATE-TREND-1209.md plus
handoff/gate-trend-1209/ (4 briefs, host key, work files, scripts). No code, test or host change. JOBS: none (log
and ops.db reads only).

## Findings in force
* Turbo-off on the CI gate host: per-test ratio after/before is 1.00 (main nextest) and 0.94 (native). Fixed steps
  are flat. Cost ≤0.3 min per train (the so/libc-archive growth, partly code). Temperature data shows the change
  took effect. No frequency history is recorded.
* The rise in the CI gate averages is train mix: the Direct-tier share went from ~50% to ~3%, and compile-heavy Full
  trains from 1 of 3 to ~60–70%. The CI gate host is also shared now (mean slots 1.0 → 2–5; load vs nextest wall
  r=0.58).
* Like-for-like Full trains are not slower: light 20.8 → 23.5 min median (quiet ones 18.1–18.6); heavy 34.2 → 28.7.
* New work: `header_check_cache_follows_its_inputs` (GATE-XTASK-TESTS-PATH) at ≈150 test-s, which hides in the tail
  on quiet trains. STRTOD-PARSE-CORE and STATIC-MALLOC-INTERNAL: no measurable cost.
* Story gates: CPU per job doubled on every host, and the host mix moved toward the slowest host. Plants: flat since
  11-27; the alert's anchor is older.

## Open questions / rulings
* GATE-HOST-QUIET changes dispatch on the CI gate host: RULING NEEDED (owner/coordinator).
* Plants anchor (4.1 min) predates 11-27; re-anchoring is the owner's yes.

## Do not redo
Per-test extraction over trains 1076–1145 is in handoff/gate-trend-1209/*.txt; scripts in scripts/ (ext.py on the
gate host, the rest read ops.db read-only).

## Exact next step
Coordinator: rule on GATE-HOST-QUIET; dispatch NEXTEST-TAIL-SHARD (largest ruling-free saving), then
GATE-VARIANT-BUILD-OVERLAP (measure-first) and STORY-GATE-CPU-SPLIT.
