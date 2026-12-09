# GATE-TREND-1209: why CI and story gates grew after 12-08: clock versus work

Planning report. No code or test change; no host setting changed. Sources (read-only): the CI gate host's
`~/logs/ci-gate-*.log` / `*.affected.log` (`step:` lines and nextest per-test lines), the ops store's `jobs`,
`ci_trains` and `metrics` tables. "Before" means before the turbo change on 12-08 06:21Z; "after" means after it.
Host names are in `handoff/gate-trend-1209/hosts.md` only. Here: G = the CI gate host; H1, H2 = the other build hosts
that run story gates.

## Summary

| Question | Answer (measured) |
|---|---|
| Clock (turbo off on G) | **About 1.00×** on test run time. 1,229 nextest tests ≥0.5 s present on both sides: after/before ratio median **1.00** (p10 0.82, p25 0.92, p75 1.07, p90 1.16), computed from 13 trains before and 12 after. Native nextest (712 tests): median **0.94**. Steps that are the same work in every train did not change: rust-dylib 69→71 s, conformance 28→28 s, native nextest 129→130 s, wl_mtmem 11→10 s. The only step that grew: `so/libc-archive` codegen, +16–19 s per train (131→147 s light, 158→177 s heavy). It had already risen before turbo-off (119–124 s on 12-02/03, 131–155 s on 12-08 before 06:21), so it is partly code growth. **Turbo-off cost is at most about 0.3 min per train.** G's max temperature fell from 76–81 °C to 62–67 °C at 06:21, so the change took effect. No frequency history is recorded anywhere I can read (the ops metrics are load1, psi, slots and temperature); G reads 3.40 GHz on all CPUs now. |
| Why the CI-gate averages rose | **Train mix, not clock.** (1) Direct-tier trains (0.8–9 min) were 4 of 8 trains on 12-02 and 4 of 7 on 12-03, but 1 of 26 on 12-08 after 06:21 and 0 of 10 on 12-09. Per-day means that include them (13.0 min / 96 CPU-min on 12-03) are mostly measuring this share. (2) Among Full trains, compile-heavy trains (the change touches workspace crates, so test binaries and feature-variant test sets recompile) were 1 of 3 on 12-03, but 14 of 25 on 12-08b and 7 of 10 on 12-09. (3) G is shared: mean running slots during a train were about 1.0 on 12-01–03 and 2–5 after 12-08. Mean load1 correlates with nextest run wall at r = 0.58 (n = 54, about 5.6 s per unit of load). |
| Like-for-like Full trains | Light (no crate recompile): before median **20.8 min** wall / 172 CPU-min (n=13, 16.0–30.9); after **23.5 / 184** (n=12, 18.1–29.7). Quiet light trains after (1112, 1120, 1136, 1142: 18.1–18.6 min) are **faster** than before. Heavy: before **34.2 / 228** (n=6, 32.3–40.3); after **28.7 / 229** (n=21, 24.5–40.2). |
| New work | 95 more nextest tests in the main run (7,588→7,683) and 16 in the native run. New tests sum to 174 test-seconds; 134 s of that is one test, `xtask headers::slices::s12::tests::header_check_cache_follows_its_inputs` (GATE-XTASK-TESTS-PATH, f556e78f7, 12-08; 51–58 s at first, 122–283 s since train 1116, median ≈150 s). On quiet trains it finishes inside the existing long tail (nextest run wall 487–534 s after vs 507–528 s before), so it adds CPU but not wall. STRTOD-PARSE-CORE (train 1145): no test over 0.5 s named for it; train 1145 nextest run 534 s, conformance 29 s, so **no measurable cost**. STATIC-MALLOC-INTERNAL: conformance step is flat at 27–29 s, so **no measurable cost**. |
| Story gates (+95%) | Median wall 13.0→24.7 min (n = 49 → 56), median CPU 53→100 CPU-min. Every host got slower: H1 23.7→32.5, G 10.7→20.0, H2 12.0→15.9 min. The share on H1, the slowest host, rose from 33% to 43%. All story gates are Direct tier on both sides. CPU per job doubled on every host, H2 and H1 included, where nothing changed, so this is **work per gate (selection size or compiles), plus contention on G; not the clock**. Which of the two, per job, is open (see "Open"). |
| Plants (+242%) | No growth in this window: median 15.0 min (11-27–12-03, n=48) vs 13.4 (12-08 after, n=56); CPU 47→39 CPU-min. The alert measures against an anchor (4.1 min) older than this window. |

## 1. Clock versus work (CI gate, Full tier)

Trains with complete step lines on 12-01..12-09, split by side of 06:21Z and by whether `test/test-sets` recompiled
(>100 s: heavy). Step medians in seconds:

| step | before light | after light | before heavy | after heavy |
|---|---|---|---|---|
| test/tests-nextest (compile + run) | 518 | 644 | 650 | 722 |
| so/total | 163 | 182 | 221 | 240 |
| so/libc-archive | 131 | 147 | 158 | 177 |
| test/test-sets | 62 | 69 | 132 | 133 |
| test/tests-native-nextest | 129 | 136 | 129 | 130 |
| test/tests-interposed-niji-boundary | 44 | 48 | 80 | 82 |
| test/native-examples | 1 | 0 | 69 | 81 |
| test/rust-dylib | 69 | 72 | 69 | 71 |
| test/tests-native-setup | 0 | 0 | 61 | 66 |
| test/conformance | 28 | 27 | 28 | 28 |

The nextest step after the change is wider (light p25–p75 run wall about 506–750 s, against 507–528 s on quiet
trains before). The extra time follows load on G, not the clock. On trains 1116–1119 and 1123–1125, the same long
tests ran 1.3–2.6× slower (for example `network_headers_pass_header_check` at 194 s quiet against 299–451 s), while
mean load1 was 39–57 against 12–17 on 12-02/03. Per-train numbers are in the handoff work files.

**Turbo-off cost:** at most the `so/libc-archive` growth, 16–19 s per train (≤0.3 min), and that figure includes
code growth. For gate minutes the clock is negligible. The CPU-minute rise in the coordinator's per-day figures
comes from the train mix (Direct share and heavy share), not from frequency.

## 2. New work since 12-03

| what | origin | cost per Full train | affects wall? |
|---|---|---|---|
| `header_check_cache_follows_its_inputs` (three header_check.py runs plus unit_cache self-test) | GATE-XTASK-TESTS-PATH, f556e78f7 (12-08) | 122–283 test-s (median ≈150) | Not on quiet trains (finishes in the tail behind longer tests). It is now the 4th-longest test and runs in the tail. |
| 93 other new tests in the main nextest run | various | ≈40 test-s total | No |
| `heap_threads statistics_never_read_below_the_blocks_live_throughout` (the whole interposed-niji-boundary nextest run) | pre-existing | 37–110 s, load-sensitive (47 s quiet) | Yes: a single test in a serial step, +30–60 s on loaded trains |
| STRTOD-PARSE-CORE 10^7 cross-check | 8a48b5a40 | none measurable at train 1145 | No |
| STATIC-MALLOC-INTERNAL conformance | — | conformance flat 27–29 s | No |

The nextest run wall is set by its longest tests, not by total test-seconds. About 9,100 test-seconds on 48
threads would ideally take ≈190 s, but the run takes 490–530 s quiet. The longest tests are
`iconv_codespace_products builtin_codec` (348–434 s), `niji-locale reference generated_sources_carry_the_probed_*`
(250–290 s), `generated_root_collation_is_the_reference` (190–296 s), `generated_sources_take_the_r*` (228–267 s)
and `network_headers_pass_header_check` (174–217 s).

## 3. Story gates and plants

Story gate jobs (rc 0, label like `%gate%`, CI gates excluded). Wall in minutes, p25/median/p75; CPU in median CPU-minutes:

| period | all | H1 | G | H2 |
|---|---|---|---|---|
| 11-27..12-03 | 3.9/13.0/23.4, CPU 53 (n=49) | 19.2/23.7/37.2, CPU 78 (16) | 3.1/10.7/18.0, CPU 45 (24) | 3.0/12.0/13.0, CPU 48 (9) |
| 12-08 before 06:21 | 9.2/12.7/21.3, CPU 60 (15) | 21.3/27.8/37.3 (5) | 6.7/10.6/12.7 (7) | 12.5/12.7/20.8 (3) |
| 12-08..09 after | 14.4/24.7/35.2, CPU 100 (56) | 27.9/32.5/46.6, CPU 114 (24) | 8.8/20.0/28.2, CPU 78 (17) | 9.7/15.9/24.8, CPU 83 (15) |

Breakdown: host mix (more jobs on H1) adds about 2 min to the all-host median. The rest is more CPU per gate on every
host (the design-series stories touch core crates, so their direct tier selects and recompiles more), plus
contention on G. The turbo change explains none of it on H1/H2 and, by section 1, almost none on G.

Plants (rc 0): 11-27..12-03 median 15.0 min (p25 9.1, p75 31.2; n=48); 12-08 after 13.4 (6.6/27.2; n=56). The +242%
is measured against an anchor older than 11-27, not a change since 12-03.

## 4. Fixes, ranked (briefs in handoff/gate-trend-1209/)

| rank | id | saves | changes what is tested? | needs |
|---|---|---|---|---|
| 1 | GATE-HOST-QUIET | ≈5 min per CI train (after-light median 23.5 vs quiet light 18.1–18.6; loaded heavy trains up to 40 min vs quiet 24.5–26.9) | No | **RULING NEEDED**: a dispatch or host setting (story jobs on the CI gate host) |
| 2 | NEXTEST-TAIL-SHARD | up to ≈3 min per Full train (run wall 490–530 s, bounded by single tests up to 434 s; ideal ≈190 s), plus story gates that select those tests | No (same assertions, split into shards) | brief ready |
| 3 | GATE-VARIANT-BUILD-OVERLAP | heavy trains only (now ~60–70% of Full trains): measure first; upper bound ≈3.5 min (test-sets 133 + native-setup 66 + native-examples 81 − their run time, overlapped with the nextest tail where cores sit idle) | No | brief ready |
| 4 | STORY-GATE-CPU-SPLIT | finding work: which of selection size or recompiles doubled story gate CPU | No | brief ready |

## Status (GATE-TREND-1209-2, 2026-12-09)

* The four briefs are all stories now (`ops planning-check`: every brief in handoff/gate-trend-1209/ has a story).
  GATE-HOST-QUIET was ruled (#9613). The plants anchor (#9614) is still open and is the owner's call.
* Clock state on G, read-only, 08:08Z: `intel_pstate/no_turbo` = 1, `scaling_max_freq` 3.4 GHz,
  `cpuinfo_max_freq` 4.0 GHz, driver `intel_cpufreq`, governor `schedutil`. Turbo is off as recorded.
* Caveat on the 1.00 per-test ratio. If the cores had run at the full 4.0 GHz before the change, capping them at
  3.4 GHz would make CPU-bound work up to 1.18× slower. The fixed CPU-bound steps moved much less than that
  (rust-dylib 69→71 s, +3%; native nextest 129→130 s). The likely reading is that under a full 48-thread gate load
  the all-core clock before the change was already close to 3.4 GHz (power or thermal limit; G ran at 76–81 °C).
  Nothing recorded the frequency, so this is an inference, not a measurement. It does not change the result: the
  measured cost of the change is at most 0.3 min per train. A `scaling_cur_freq` or turbostat sample in the ops
  metrics would settle it.

## Open

* Story gate logs on the hosts do not carry per-test lines in the CI format. The per-job split between a larger
  direct-tier selection and more recompiles is not measured (brief 4).
* Plants anchor: whether to re-anchor is the owner's decision (the anchor rises only with the owner's yes).
  The data above shows no growth since 11-27.
* No CPU frequency history exists. If clock questions recur, recording `scaling_cur_freq` (or turbostat) samples in
  the ops metrics would answer them directly. That is an ops change, not made here.
