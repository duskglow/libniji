# GATE-TREND-1210: what still over-selects in story gates after the 12-09/10 selection fixes

Branch `task/gate-trend-1210` (handoff files only; no code changes). Planning; JOBS: none. Replays were run on
origin/next 611a2680a (role shiki:~/w/sh4, synced). Scripts and data: `~/w/.scratch/GATE-TREND-1210/` (bin/xt.py
extracts gate logs on a host, bin/ci_cost.py extracts the per-binary cost table from CI logs on mei, bin/replay_par.sh
runs the replays, bin/an1..an6.py do the analysis, and data/*.txt holds the outputs). Do not redo the extraction.

## Population and method
* ops.db `jobs`, kind `named`, label matching `gate` (the trend metric's filter), started 12-07T03:00..12-10T03:00:
  131 jobs (keke 53, mei 47, shiki 31). **11 are not gates.** They are plants, lint and xtask jobs of stories with
  "gate" in their names (`gate-variant-build-overlap-3-plants`, `gate-host-quiet-3-lint`, ...), median 4.3 min. The
  metric counts them; brief TREND-GATE-LABELS. That leaves 120 full `affected --run` logs (mei 44, keke 45, shiki 31).
  None was overwritten after its job (mtime within 10 min of the job's end).
* For each gate: changed files, the selected targets (the `test:`/`lib:` lines and their first reason) and the step
  times. Every changed file (1,136 unique) and every gate's whole file list were replayed with
  `affected --list --tier direct` on next. The replays used the built `target/debug/xtask` binary, whose output is
  identical to `cargo xtask affected --list`; checked on crates/boundary/src/ffi.rs.
* Per-target cost: the median nextest test-seconds per binary and pass, over the 68 CI full runs on mei in the same
  window (343 binaries; the median run is 10,434 s main pass, 2,028 s native, 68 s interposed). These were converted
  to story-gate step-seconds by host, fitted on the 120 gates: mei 0.263, shiki 0.367, keke 0.553 (pooled; per-gate
  q1..q3 0.18..0.30, 0.28..0.47, 0.39..0.80). So per-target minutes are good to about ±30%.
* Gate wall from steps: `W = max(xtask-no-products, products + tests/2) + xtask-fresh-products + other` fits the
  logged walls: ratio median 0.97 (q1 0.83, q3 1.09), absolute error median 2.4 min. The "wall/d" savings below are
  W before minus W after, summed per day. They are upper bounds: they assume the targets in question are not
  selected at all.

## Measurement (120 gates, 3 days: 40 gates/day, 930 gate wall-min/day)
| | n | median | q1 | q3 | max | 3-day sum |
|---|---|---|---|---|---|---|
| gate wall (summary, min) | 120 | 19.6 | 11.9 | 29.1 | 93.5 | 2,790 |
| xtask no-products step | 96 ran | 10.4 | 6.0 | 18.8 | 36.1 | 1,499 |
| products step | 111 ran | 8.3 | 4.9 | 11.3 | 20.0 | 1,027 |
| target test steps | 120 | 4.1 | 0 | 19.3 | 103.8 | 1,554 |

| host | gates | wall median | share of wall-min | xtask step median |
|---|---|---|---|---|
| keke (4 run CPUs) | 45 | 29.7 | 56% | 25.3 |
| shiki | 31 | 16.4 | 19% | 10.1 |
| mei | 44 | 12.5 | 25% | 9.5 |

| targets selected | gates | wall median | tests step median | wall-min (3 d) |
|---|---|---|---|---|
| 0 | 45 | 12.5 | 0 | 649 |
| 1-9 | 19 | 12.6 | 2.4 | 297 |
| 10-49 | 20 | 19.8 | 11.1 | 438 |
| 50-149 | 9 | 25.2 | 18.8 | 243 |
| 150+ | 26 | 37.8 | 35.3 | 1,075 |

The longest chain is the xtask step in 45 gates (850 wall-min) and products+tests in 66 (1,844).

**Then vs now (the same 120 file lists, log vs replay on next):** targets selected per gate median 3 → 3, q3 108 → 141,
sum 7,317 → 7,451. Calibrated target step-min 1,553 → 1,579 (3 days). The full xtask suite ran in 96 gates; next selects
it in 67, and 29 now run only the records/ reader filters (XTASK-RECORD-READERS). Those 29 gates had 179 step-min/day of
xtask step, which is worth at most 24 wall-min/day by W. **The fixes since 12-09 did not narrow the target selection
of this population at all.** SELECT-CORE-SUPPORT-HELPER and the packaging fix touch files these gates rarely changed.

## Causes, ranked by wall-min/day (rule = the reason the replay gives; "only" = targets no other rule selected in that gate)
| # | cause | selected step-min/d | only-by step-min/d | wall-min/d (upper) | gates/3d | verdict |
|---|---|---|---|---|---|---|
| 1 | xtask code changed → the whole xtask suite | 221 (xtask step) | - | ≤56.6 | 46 | right by the current rules; narrowing = ruling (below) |
| 2 | module-graph names rule: test names the module or a one-hop user (`names X`) | 180.6 | 106.9 | ≤37.8 | 44 | unproven: ruling #9714, measure first |
| 3 | layout tests for anything linked into libc.a | 99.1 | 86.4 (hot_text_products 74.9) | ≤34.6 | 59 | selection right; the cost is one target |
| 4 | section reach: spec section of a C entry the change reaches | 147.3 | 75.4 | ≤26.9 | 37 | unproven: ruling #9714 |
| 5 | a file read by code whose only readers are xtask modules → the whole xtask suite (no xtask/ file changed) | 99.1 (xtask step) | - | ≤20.9 | 22 | **over-wide** |
| 6 | crate root file (all dependents) | 28.4 | 22.6 | ≤15.6 | 2 | right (a crate root reaches the crate) |
| 7 | test names an exported symbol | 40.9 | 22.4 | ≤11.1 | 3 | not examined (small) |

Name-rule cost by matched name (step-min/d): data 30.7, errno 28.2, heap 21.7, search 12.8, cpu 12.5, locale 10.1,
selftest 9.6, native 7.4. These are real references (e.g. crates/core/tests/s12_stdio_clauses.rs `use
niji_boundary::data`), not word collisions. What is unknown is whether a test that names `data` runs the changed
function of `thread.rs` (data is its one-hop user). That is the open question in ruling #9714.

## The top five changed files (targets + xtask suite, calibrated step-min/day over the gates that changed them)
| file | gates | targets | step-min/d | marginal/d | verdict, evidence |
|---|---|---|---|---|---|
| crates/boundary/src/thread.rs | 7 | 163 | 87.8 | 32.5 | Section reach 45.2/d, names 29.4/d, layout 12.2/d. The layout part is right. The rest is module-granular (s12_stdio_clauses and s10_math_symbols via `data`; iconv_codespace_products 7.9/d via section reach). Not shown over-wide without coverage: BOUNDARY-TEST-REACH-2 |
| crates/boundary/src/heap.rs | 5 | 157 | 74.9 | 18.0 | Same pattern: section 35.3, names 28.5, layout 10.5. Same brief |
| xtask/src/so.rs | 8 | 3 | 55.2 (xtask 41.8) | 5.9 | Right: so.rs builds the products. The bounded set (xtask suite, layout-check, layout tests) is what it can change |
| spec/tools/header_check.py | 8 | 0 | 46.7 (xtask) | - | **Over-wide**: the replay's own note names one reader, `xtask/src/headers/slices/s12.rs`, but the whole xtask suite runs (10-25 min). records/ already selects only its reader tests (#9761). Brief XTASK-DOC-READERS |
| xtask/src/affected.rs | 11 | 0 | 46.3 (xtask) | - | Right by the current rule (xtask code → xtask suite; the shard ruling #9713). Its own tests are `affected::` plus xtask/tests/affected_mode.rs, so a per-module xtask narrowing would cut it. RULING NEEDED |
Next: caller_alloc.rs 41.7/d (names 23.5), legacy/stdio_compat.rs 34.2/d (section reach 19.9), boundary/ffi.rs
34.2/d (marginal 0: the other files of its gates select the same targets).

## Minutes the set would save per day (wall, W model, upper bounds; not additive across rows 2 and 4)
* Over-wide with evidence (cause 5, brief XTASK-DOC-READERS): ≤20.9 wall-min/day (≤99 step-min/day). This assumes
  the reader filters cost nothing. The step time of the reader-filter variant has not been measured yet.
* If the xtask per-module narrowing is ruled in (cause 1, part of it): up to ≤56.6/day.
* Pending the coverage measurement (causes 2 and 4): ≤37.8 and ≤26.9/day.
* Not selection: the layout target's cost (cause 3), ≤34.6/day. Brief HOT-TEXT-PRODUCTS-COST measures first.
* Host: keke runs 56% of the gate wall-min, with a 2.4× xtask step against mei/shiki. This is a capacity question for
  the coordinator (already raised by STORY-GATE-CPU-SPLIT-2).
For scale: the anchor gap (19.6 → 12.7 min) is about 7 min × 40 gates = 276 wall-min/day.

## Briefs (handoff/gate-trend-1210/)
1. XTASK-DOC-READERS: a doc or data file whose readers are xtask modules selects those modules' tests, not the whole
   suite. Smallest; over-wide with evidence; RULING NEEDED because it extends #9761.
2. HOT-TEXT-PRODUCTS-COST: measure where hot_text_products' 640 CI test-s go (one test is 124 + 83 s; the native
   pass is 241 s), then cut it without testing less. Stack on HOT-TEXT-COUNTS-ON-PASS (running, same file).
3. BOUNDARY-TEST-REACH-2: the never-submitted BOUNDARY-TEST-REACH (ruling #9714), with these numbers and the two
   rules named.
4. TREND-GATE-LABELS (ops): the trend's gate filter counts 11 non-gate jobs per 3 days.

## Rulings to ask
* XTASK-DOC-READERS extends #9761's narrowing to docs and data read by xtask modules. Recommend yes, on the same two
  conditions.
* Per-module narrowing of the xtask suite when xtask code changes (cause 1). Recommend measuring first: the xtask
  module graph is the same kind of rule that ruling #9714 asks to measure for crates.

## Open, not done
The reader-filter xtask step time (no gate since XTASK-RECORD-READERS has run long enough to show it). Why keke's
xtask step is 2.4×: earlier runs measured CPU allotment (4 run CPUs), not followed here.

## Exact next step
Coordinator: submit XTASK-DOC-READERS (ruling first), BOUNDARY-TEST-REACH-2, then HOT-TEXT-PRODUCTS-COST once
HOT-TEXT-COUNTS-ON-PASS lands. TREND-GATE-LABELS goes to the ops queue.
