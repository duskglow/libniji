# PLANTS-TREND-1210: where the planted-fault time goes now, and the next lever

Branch `task/plants-trend-1210` (from origin/next 611a2680a). Planning only: no code changed, no build jobs run.
Sources (read-only): the `jobs` table of `~/state/ops.db` on chisato (kind `named`, label with "plant"), the job logs
`~/logs/<label>.log` on mei, keke and shiki (495 of 495 plants jobs since 11-20 found), the per-plant and per-build
logs still on the hosts (29 plants, 5 product builds), the plants files committed under `handoff/` (planted file per
plant), `ops/trend.py` (how the metric is computed). Scripts: `handoff/plants-trend-1210/scripts/`, raw tables:
`handoff/plants-trend-1210/data/`.

## Short answer

- **The 4.1-minute anchor measured a different procedure.** It is the median of the 10-19..10-25 week (305 jobs),
  set on 11-27 (`backlog/PIPELINE-TEST-TIME-1127.md`). The plants that week were hand-written scripts run in the tree:
  4-7 plants each, every plant ran one crate's tests, with no copy, no `cargo xtask so` baseline and no product
  rebuild (logs `s18er-plants`, `mcmid2-plants`, `strvec-plants`, `mh2-plants` on keke). `cargo xtask plants` reached
  next on 11-04 and became required on 11-05 (PLANTS-REQUIRED-2), with a product rebuild for every mutant whose
  command reads the products. The weekly median then went from 5.9 (11-02) to 22.1 (11-09..19). That is a step from
  the new procedure, not slow growth. The fixes since then (copies, warm copy, rebuild-only-needed) brought it down to
  14.4.
- **What dominates now (12-08..12-10, 892 job-minutes a day, 48 jobs a day):** per-mutant work is 82% of it. That
  splits into each plant's own command, mostly its cargo compile of the test binary (444 min/day), and the product
  rebuild with the mutant (285 min/day). The baseline `so` of each copy takes the rest (163 min/day). Across these,
  **keke's 4-CPU slots** produce 54% of the minutes (485 min/day) from 36% of the jobs.
- **The landed and running stories barely move the trend.** PLANTS-NO-PRODUCTS-REBUILD skips rebuilds that cost
  about 15 copy-minutes a day in this window (records, xtask tools, bench, validation files): under 1%.
  REPEAT-BUILD-ONCE is about `affected --run` repeat loops, not plants jobs. PLANTS-BASELINE-TIMEOUT prevents rc 2
  baselines: none since 12-08 and 2 in 11-20..26.
- **Next levers, smallest first (estimated minutes saved per day, at 12-08..10 volume):** release-profile plants
  35-55 (while the libm series runs); xtask plants built at a lower opt-level ~60-70; one shared baseline build per
  run 40-60; bigger plants slots on keke up to ~185; product rebuild narrowed to what the command reads 70-115.
  Planting fewer plants per job is a ruling, not a brief: 176 min/day go to plants beyond the 6th of a job. Briefs are
  in `handoff/plants-trend-1210/`.

## 1. The measurement

### Wall time per plants job, by period (all hosts; true plants jobs only, wall > 60 s as the metric counts)

| period | n | <2 | 2-5 | 5-10 | 10-20 | 20-30 | 30-45 | 45-60 | >60 | p25 | median | p90 | hosts |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| anchor 10-19..25 | 305 | 17% | 41% | 25% | 13% | 2% | 2% | 1% | 0% | 2.5 | 4.1 | 13.8 | kanon 23 keke 148 mei 84 shiki 50 |
| 11-02..08 | 328 | 3% | 38% | 27% | 20% | 7% | 3% | 1% | 1% | 3.6 | 5.9 | 21.0 | kanon 33 keke 143 mei 85 shiki 67 |
| 11-09..19 | 448 | 0% | 1% | 15% | 28% | 21% | 17% | 6% | 12% | 13.0 | 22.1 | 64.5 | kanon 47 keke 151 mei 181 shiki 69 |
| 11-20..26 | 345 | 0% | 0% | 8% | 28% | 28% | 21% | 8% | 6% | 16.5 | 24.2 | 48.0 | keke 170 mei 142 shiki 33 |
| 11-27..12-07 (pause) | 47 | 4% | 17% | 13% | 23% | 13% | 28% | 2% | 0% | 6.2 | 15.4 | 37.2 | keke 15 mei 22 shiki 10 |
| 12-08..10 | 98 | 5% | 14% | 16% | 32% | 13% | 13% | 2% | 4% | 6.6 | 14.4 | 36.7 | keke 36 mei 36 shiki 26 |

The trend metric (`ops/trend.py`) takes every `named` job whose label contains "plant". That includes the gate, unit
and precheck jobs of stories named PLANTS-* (18 of 116 jobs in the week of 12-07, median 11.9). It moves the median by
0.3 minutes (14.1 with them, 14.4 without). Weekly medians of the metric: 4.1, 6.0, 20.7, 22.2, 25.9, 14.2, 14.1
(`data/weekly-trend-metric.out`).

### Per kind and period (from the job logs; minutes; kind = the planted file's area)

"library" means crates/ (outside tests), csys/ or layout/; "headers" means headers/, libc-include/ or include/;
"tooling" means xtask/, tools/, records/, spec/, validation/, bench and docs; "tests" means files under tests/. A job
with any library plant counts as library. min/p = minutes per plant ((wall − baseline so) × copies / plants);
so / rebld / rest = median minutes of the job's critical path. rest is the baseline commands plus every plant's own
command, including its cargo build, plus setup.

| period, kind | jobs | wall med | p90 | plants med (p90) | min/p | cpu/wall | jobs rebuilding products | so | rebld | rest |
|---|---|---|---|---|---|---|---|---|---|---|
| 11-20..26 library | 163 | 26.0 | 48.5 | 5 (12) | 5.9 | 3.3 | 87% | 9.7 | 9.8 | 4.7 |
| 11-20..26 headers | 44 | 30.6 | 59.9 | 6 (20) | 3.9 | 3.0 | 98% | 14.0 | 5.8 | 5.9 |
| 11-20..26 tooling | 117 | 22.6 | 44.1 | 6 (11) | 4.0 | 3.1 | 89% | 10.1 | 4.8 | 6.7 |
| 11-20..26 tests | 21 | 19.4 | 32.3 | 3 (6) | 3.5 | 3.4 | 100% | 10.2 | 3.4 | 2.3 |
| 12-08..10 library | 58 | 16.2 | 39.1 | 6 (13) | 3.5 | 2.8 | 60% | 3.5 | 5.1 | 3.7 |
| 12-08..10 headers | 6 | 6.7 | 17.0 | 6 (11) | 1.3 | 2.6 | 33% | 0.0 | 0.0 | 4.5 |
| 12-08..10 tooling | 30 | 11.3 | 32.3 | 6 (11) | 2.5 | 3.1 | 33% | 0.0 | 0.0 | 6.2 |
| 12-08..10 tests | 8 | 8.6 | 16.3 | 4 (8) | 0.8 | 2.6 | 12% | 4.6 | 0.0 | 2.9 |

Per week, the same columns are in `data/report.out` (weeks of 11-16, 11-23, 11-30 and 12-07). The design-series
library stories stay the slowest kind: median 16.2 min against 11.3 for tooling.

### 12-08..10 by what the job does (`data/cextra.out`)

| group | jobs | wall p25 / med / p75 / p90 | min per plant | job-min/day |
|---|---|---|---|---|
| no product work (no so, no rebuild) | 44 | 3.0 / 6.7 / 12.4 / 32.3 | 2.0 | 222 |
| baseline so, no per-mutant rebuild | 10 | 6.6 / 11.7 / 27.8 / 33.2 | 1.7 | 86 |
| so + per-mutant product rebuild | 48 | 13.9 / 19.2 / 28.9 / 38.1 | 3.8 | 584 |
| keke (4-CPU slots) | 37 | 13.5 / 26.3 / 31.5 / 39.1 | 5.5 | 485 |
| mei (6-CPU slots) | 39 | 2.7 / 6.2 / 13.0 / 18.8 | 1.1 | 147 |
| shiki (12-CPU slots) | 26 | 11.0 / 16.2 / 27.2 / 42.0 | 3.3 | 260 |
| 6 plants or fewer | 56 | 5.0 / 11.7 / 17.0 / 27.8 | 3.2 | 357 |
| more than 6 plants | 46 | 7.6 / 18.8 / 33.1 / 46.2 | 3.1 | 535 |

The like-for-like comparison with the anchor is the "no product work" row: median 6.7 min with 6 plants per job,
against 4.1 min with 4-7 hand-run plants. The difference is the copy, the warm sync and the baselines.

### Builds (seconds; `data/report.out`)

| item | keke | mei | shiki |
|---|---|---|---|
| product rebuild with the mutant, ungrouped, per plant: n / median / p90 | 940 / 206 / 477 | 693 / 92 / 272 | 334 / 102 / 421 |
| same, traced layout | 13 / 565 / 2796 | 43 / 339 / 938 | 9 / 293 / 449 |
| baseline `so` per copy, 12-08..10: n / median / p90 | 21 / 341 / 830 | 19 / 247 / 382 | 18 / 501 / 577 |
| baseline `so` per copy, 11-20..26: median | 812 | 393 | 555 |

The step lines of the surviving product builds, one `crates/boundary` mutant each: mei 205 s and keke 478 s in
total. Steps, mei / keke: early-data 12 / 65, cargo-libc 30 / 114, libc-archive 56 / 152, early-cargo-ld 72 / 182,
early-cargo-ldconfig 94 / 135, early-cargo-localedef 11 / 127, cargo-libm + libm 80 / 119, cargo-libresolv 25 / 40,
layout 17 / 21, utilities 8 / 8. One keke rebuild (HEAP-TEST-NODE-PIN-2) spent 2746 s in libc-archive.

Per-plant logs that survive show that a plant's own command is mostly its cargo build. On xtask files
(SELECT-CORE-SUPPORT-HELPER, shiki), the build took 90 and 99 s and the tests 4 s. On mq-open (keke), the build took
81 and 83 s and the tests 11 s.

Build class of every plant (11-20..26 → 12-08..10): rebuilt with the mutant 1 694 → 203; baseline products reused
403 → 65; no products 57 → 486. PLANTS-REBUILD-ONLY-NEEDED (12-08) is what moved the jobs from "rebuild" to "none".

### Plant-phase commands, 12-08..10 (`data/detail.out`)

| command class | jobs | rest, job-min/day | rest per plant, median (min) | wall median |
|---|---|---|---|---|
| `cargo test -p xtask ...` | 27 | 143 | 2.2 | 12.1 |
| `cargo test -p <crate> [--test t]` (dev) | 54 | 122 | 0.7 | 14.1 |
| `cargo xtask affected --run ...` | 6 | 85 | 3.8 | 28.6 |
| `cargo test --release ...` (libm series, 13 plants each) | 4 | 75 | 6.1 | 39.9 |
| python spec tools | 10 | 19 | 1.3 | 6.6 |

Reruns are not the cost. In 11-20..26, every job but the last of each story took 4% of the wall time, and jobs with
rc ≠ 0 another 4%. In 12-08..10 the figures were 4% and 2%, and the median story ran one plants job. Copies: the
median is 2, and the auto rule allows at most 2. cpu/wall has a median of 2.8, on slots of 4, 6 or 12 CPUs.

## 2. Causes ranked by the minutes they cost per day (12-08..10)

| # | cause | job-min/day | evidence | lever (brief) | est. saved/day |
|---|---|---|---|---|---|
| 1 | Each plant's own command rebuilds its test binary after the mutant | 444 | rest column; per-plant logs show build at 87-96% of a plant | xtask plants at lower opt-level (XTASK-PLANT-BUILD-OPT); release plants without fat LTO (PLANTS-RELEASE-TEST-PROFILE) | 60-70 + 35-55 |
| 2 | Product rebuild with every mutant whose command reads the products (48 of 102 jobs; 33 of them `cargo test -p <crate> --test <t>`) | 285 | build lines; `so` steps rebuild ld.so, ldconfig, localedef, libm and libresolv for a libc-only mutant | narrow the per-mutant rebuild to the products the command reads (SO-MUTANT-PRODUCTS) | 70-115 |
| 3 | Baseline `so`: each copy builds its own, in parallel, always a cache miss (`target/so-cache` is pruned by the warm sync; per-copy build tag) | 163 | so lines; PLANTS-COPIES: 377 s serial vs 564-574 s per copy on a 4-core slot | one shared baseline build per run (PLANTS-ONE-BASELINE) | 40-60 |
| × | keke's plants run in 4-CPU slots: rebuild 2.2× and per-plant 5× mei's | 485 of the 892 | host rows above | bigger keke slots for plants, or routing (PLANTS-SLOTS-KEKE, ops) | up to ~185 |
| × | Plants beyond the 6th of a job | 176 | job sizes | ruling (below), no brief | up to 176 |
| × | At most 2 copies, although cpu/wall is 2.8 on 12-CPU slots | ≤ 140 ideal | copies column | 3-4 copies on slots of 12 or more CPUs (PLANTS-COPIES-WIDE) | ≤ 60 (shiki only today) |

The rows marked × cut across 1-3; their savings overlap with those rows and must not be added up. Every saving above
is an estimate. Each brief's step 0 measures it before any change, with a decision rule.

## 3. Rulings needed

- **The anchor.** 4.1 min measured hand-run, in-tree, crate-test plants without products. Recommendation: split the
  metric like the CI classes (owner 12-08, #9156): `story plants jobs [products]` (a baseline `so` or a rebuild in the
  log) and `[no products]`. Bootstrap both from the first 7 days after the levers here land. Today they would be 19.2
  and 6.7. At the same time, count only plants jobs (a label ending in `plants`, `plants-N` or `plantsN`), not the
  gate jobs of PLANTS-* stories. Until then the 4.1 anchor keeps the alert open whatever these levers achieve.
- **Fewer, better plants.** 46 of 102 jobs plant more than 6 times (p90 13, max 20). Recommendation: guidance, not a
  cap. One plant per distinct behaviour that is changed or added, and a reason in the plants file above 8. Saves up
  to 176 min/day. It is a process choice with a coverage cost, so it is the owner's.

## Handoff

- Head: see the commit that adds this file. Decisions in force: none (planning). The scripts re-run from chisato:
  `q2.py` and `combine.py` read ops.db; `ana.py` and `tmpl.py` run on each host with `python3 -I`.
- Open: the savings are estimates, and the briefs measure first. The surviving per-plant logs are few (29) because
  zram and plants directories are cleaned. PLANTS-NO-PRODUCTS-REBUILD's "plant in Ns" lines (since 12-09) now give
  per-plant wall time in every log, so re-measure after a week of them.
- Do not redo: the history from 10-19 (anchor composition) and the per-host build medians above.
- Next step: submit the briefs in `handoff/plants-trend-1210/` in this order: PLANTS-RELEASE-TEST-PROFILE,
  XTASK-PLANT-BUILD-OPT, PLANTS-ONE-BASELINE, PLANTS-SLOTS-KEKE (ops), PLANTS-COPIES-WIDE, SO-MUTANT-PRODUCTS. Put the
  two rulings to the owner.
