# CI-GATE-TREND-CAUSE: why the instruction check and the CI gate grew, and the fixes

Planning report (no code change). Every number names its source. "Instr host" = the Zen 1 host (AMD EPYC 7551,
60 vCPU) that runs the CI instruction check in an M slot (4 threads). "Measure host" = the Skylake-SP host (Xeon
Platinum 8151, 6-thread slot) where this story's own measurements ran, at c356487b9 (jobrun labels
`ci-gate-trend-cause-measure`, `-measure2`, `-measure3`; scripts in the handoff note).

## 1. ci-instr: what it runs

`cargo xtask bench --counters --runs 1 --only cbench_memref,cbench_hot,cbench_startup` in the instr role (liella-ops
`ops/ci.py` `instr_cmd`; settings `ci_instr_only`, `ci_instr_wait_min` 120; slot size "M" hard-coded in `ci.py`).
It runs beside the full gate, and the train waits for both. The job has three phases, which its log reports as
`step:` lines (since 11-28):

| phase | non-product train (9ee980d0d, 12-03) | product train (c356487b9, 12-03) |
|---|---|---|
| `bench/build` (= `cargo xtask so`, release) | 377 s | 902 s |
| settle | 12 s | 12 s |
| `bench/rounds`: 1 timing round per bench, both sides | 410 s | 419 s |
| `bench/counters`: 3 counted runs per side per bench | 627 s | 624 s |
| job wall (instr host `~/logs/jobs.tsv`) | 1,426 s | 2,086 s |

**The rounds gate almost nothing here.** For these three benches `bench/budgets.tsv` has 137 `ratio_host` rows and
8 `max_ns` rows (all cbench_startup, bounds 5-8 ms). `bench/host_limits.tsv` has no rows for this CPU and these
benches: the c356487b9 log prints 138 ratio_host rows "not gated" and 0 gated. The 8 start-up rows measure
0.4-1.0 ms on this host (same log), against bounds of 5-8 ms. The instruction limits (`bench/instr_limits.tsv`, 112
rows for these benches on this CPU) are checked against the counted runs, not the rounds.

**Per bench and side (measure host, seconds):**

| bench | 1 timing round | counters-only, 2 runs/side | one counted run: libniji / glibc |
|---|---|---|---|
| cbench_memref | 6.9 | 6.8 | 0.8 / 1.6 |
| cbench_hot | 357.2 | 253.5 | 54.6 / 84.6 |
| cbench_startup | 14.0 | 13.6 | 2.7 / 4.5 |

cbench_hot accounts for 94% of the rounds and 93% of the counters. The glibc side is 61% of its counted time.
Each counted run executes the full timing loops: `MEASURE` in `bench/c/cbench_hot.c` runs 7 rounds of `iters`
per row, and `bench/c/cbench_counters.h` counts "over all of its rounds".

## 2. ci-instr: the growth, by date and commit

Daily medians of green runs (instr host `~/logs/jobs.tsv`; rounds from each log's `took N s` line; rest = wall -
rounds). Scratch scripts: `instr_join.py`, `instr_seq.py`, `instr_load.py`.

| period | wall | rounds | rest | what changed |
|---|---|---|---|---|
| 10-20..10-21 (anchor 13.7 min) | 645 | 193 | 453 | 162 timing rows |
| 10-23..11-06 | 912-935 | 277-294 | 633-647 | rows 162 -> 181 |
| 11-07..11-13 | 1,438-1,535 | 393-398 | 1,044-1,136 | step at 83b79b15e |
| 11-14..11-16 | 1,663-1,773 | 396-398 | 1,266-1,380 | trace-at-build |
| 11-17..11-23 | 1,951-2,338 | 404-409 | 1,543-1,937 | product trains +300 s |
| 11-24..12-03 | 1,426-1,615 (2,087 on 12-01) | 402-411 | 1,016-1,207 | partial fall |

The steps, each the first run that shows it:

1. **10-22 06:04, 516a62557 -> 5da383c10: +160 s, then +270 s by 10-23.** The timing rows went 162 -> 175 -> 181.
   The only bench change in the range is `bench/c/cbench_hot.c` +42 lines (the environment rows: getenv/setenv/
   putenv at 30/300/2000 variables). Rounds went 185 -> 256 s and rest 468 -> 558 s.
2. **11-07 06:14, 5872ad47e -> 83b79b15e: +640 s (799 -> 1,437 s; rounds +92 s, rest +546 s).** The step held on
   every later run. It does not follow the CI lane (A/B role) or host load: other jobs used 1.6 cores beside it
   after the step and 2.5 before (`instr_load.py`). The only change to the product build in the range is
   DL-LDSO-PRODUCT-2 (b8c1c7d01, 9a9ab2e8d: the ld.so product, `xtask/src/so.rs` +188 lines). Not isolated: why
   the *rounds* also grew 92 s. The start-up rows moved at most +18% (spawn_bin_true 689 -> 811 us), which does
   not explain 92 s.
3. **11-13 21:09, 8e045fbbe -> d53c0d551: +~200 s on both kinds of train.** 51faedd13 "Make trace-at-build the
   default of every product build" (the log marker `trace-at-build` first appears in this run).
4. **11-17 ~07:10 (train tips f7d1388f7 -> e40107432; the nearest landed tip is 82ba8df97): product trains +~300 s
   (rest 1,430 -> 1,740 s).** Candidates in the range that change the product build: c9378a18c (line tables for the
   release products) and 28a881e70 (libmvec). Not isolated between them.
5. **11-24: down ~350 s (W47 median 1,991 -> W48 1,645 s).** Cause not isolated.

Since 11-14 the rest is bimodal: ~900-1,100 s on non-product trains and ~1,450-1,800 s on product trains (a full
release rebuild; liella-ops owe #298 and PIPE-PRODUCT-REBUILD #9034 cover that part).

**Why it costs the train.** The train ends when both jobs end. ci-instr ended after the gate on 14% of W43 trains,
40-53% in W46-W48 and 86% in W49 (n=14), by a median of 154-216 s (`critical.py`, matching each train's gate and
instr labels). The parallel release check (liella-ops eb2cae3) shortens product-train gates by 316 s, so ci-instr
will be last more often.

## 3. Every train misses both product caches (instr check and gate)

`xtask/src/so_cache.rs`: `set_key` (the product cache) hashes "the whole tree", and `trace_key` hashes "the tree
but its Rust sources". Any commit, including a docs-only one, misses both. All 26 ci-instr logs that print a cache
line say `product cache miss`.

Measured (measure host, label `-measure3`): with one untracked docs file added, `so/total` took 261 s (cargo-libc
0.0 s, `libc-archive` 200 s: the re-trace and re-link). The same tree again took 5.2 s (`product cache hit`). On the
instr host a non-product train's build is 377 s (9ee980d0d). The gate builds the products twice (debug and
release); whether it pays the same miss on non-product trains is not measured here. It fits GATE-COST-1206's
"unexplained ~2 min on non-product trains".

## 4. ci-gate: what remains after GATE-COST-1206 and owe #298

GATE-COST-1206 explains the gate's growth (release start-up check +7.2 min on product trains, now parallel since
eb2cae3, -316 s; native suite +4-5 min; product rebuilds +3 min). Owe #298 narrows NIJI_BUILD_TAG (~95 s per
release build). This run adds one thing: section 3's cache miss, which may account for the 2 unexplained minutes.
The brief PRODUCT-CACHE-KEY-INPUTS measures that first. This run did not measure the independence of the serial tail
(native nextest 154 s, rust-dylib 61, interposed 45, test-sets 40, conformance 22) or the 48 long tests. Both remain
open, as THROUGHPUT-1206 left them.

## 5. Fixes, ranked by minutes saved per train

Instr-host seconds come from the instr host's logs. A cut in a phase is scaled from the measure host's per-bench,
per-side split. Briefs: `handoff/CI-GATE-TREND-CAUSE/<ID>.md`.

| # | brief | change | ci-instr saved per train | train saved |
|---|---|---|---|---|
| 1 | CI-INSTR-NO-ROUNDS | drop the timing rounds of cbench_memref and cbench_hot from the check; keep cbench_startup's round (its 8 max_ns rows); apply the instruction limits in the counted-only path | ~395 s rounds + 12 s settle = **~6.8 min** | the late margin, median 2.6-3.6 min, on 40-86% of trains: ci-instr leaves the critical path |
| 2 | CI-INSTR-NIJI-ONLY-COUNTS | count only the libniji side in CI (limits are libniji-only; the glibc ratios are informational and the merge bench keeps them) | 61% of 625 s = **~6.3 min** | instr-host time; the trend metric |
| 3 | PRODUCT-CACHE-KEY-INPUTS | key the product set and trace caches on product inputs, not the whole tree; prove the input list with a read trace | **~6 min** on non-product trains (377 -> ~10 s; 61% of trains since 11-24) | the same in the gate if it misses too (measure first) |
| 4 | CI-INSTR-COUNT-ONE-PASS | a counted run counts 1 round per row, not 7 (`ctr_end` divides by the iterations actually run) | ~6/7 of what remains after #2: **~3.5 min** | instr-host time |
| 5 | (owe #298, briefed) | narrow NIJI_BUILD_TAG | ~95 s per release build on product trains | per GATE-COST |

#1-#4 together bring the instr check from 1,426 s to about 7 min on a non-product train, and from 2,086 s to about
18 min on a product train (with #298 less). Larger slots for ci-instr (M = 4 threads on a 60-vCPU host whose other
jobs used 1-6 cores) were not measured. They would help only the build phase; measure after #3.

Rulings the briefs carry: #1 moves the CI timing of 137 ungated rows to the merge bench (no gate is lost, but the
owner set "time decides, counts explain"). #2 drops informational ratios from the CI log. #4 changes how a count is
taken, so the limits' tolerance must still hold.
