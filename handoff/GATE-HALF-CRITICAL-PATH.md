# GATE-HALF-CRITICAL-PATH: where a gate's wall time goes, and why it uses 4 of 24+ cores

Branch `task/gate-half-critical-path`, findings only: no gate, xtask, CI or ops change. Kind: planning, JOBS: none.
Window: 12-11 22Z .. 12-12 17:20Z. "Measured" = read from logs, the ops DB or a live `/proc` sample; "estimated" =
modelled from those numbers, not yet run.

## 1. Premise check (flagged as #11789)

* The CI gate's "2531 s of steps against ~1740 s wall" double-counts. The so/* substeps (578 s) sit inside `so/total`
  (235 s), and `test/products` is `so/total` again. The real `step-total` is 1718 s against a 1732 s summary. **The CI
  gate does not wait: its steps run one after another**, on a 12-core slot pin at 8.8 cpu/wall (73 % of the pin).
* Agent gates do not wait either. They are **CPU-bound inside small slot pins** while the rest of the host idles.
  The low cpu/wall is set by slot size and placement first, gate shape second.

## 2. Hosts, slots and load (measured)

| host | threads | slot config (`~/slots`) | gate pin (CLAIMS) | busy % median / p90 | PSI cpu some avg60 median / p90 | slot jobs beside a gate (mean) |
|---|---|---|---|---|---|---|
| mei | 48 (allowed 32: thermal cpuset) | N=8, tps=6, lane 7 | agent N = 6 cores; CI L = 12 | 31 / 44 | 36 / 72 | 3.7 |
| keke | 60 (VM, 1 thread per core) | N=8, tps=4 | agent N = 4 cores | 23 / 41 | 34 / 61 | 5.9 |
| shiki | 26 | N=4, tps=12 (capacity 48 > 26: overcommit) | agent N = 12 cores, **always 0-11** | 33 / 50 | 17 / 86 | 2.9 |

Live per-CPU sample, 20 s at ~17:18Z (`bin/percpu.sh`):
* keke: 4 jobs, each at 100 % on its 4 pinned cores (12-23 busy), 48 of 60 cores idle, PSI some 71.
* mei: one 6-core job at 100 % (12-17), 42 cores idle, PSI some 83.
* shiki: 2 gates and 1 plants run, **all three pinned to 0-11** (`~/slots/pins`); cores 0-11 are 52-91 % busy and
  12-25 are idle.

**Shiki defect (slots-pin, measured):** `alloc` walks layers. Layer 0 (free cores 12-20, 9 < 12) returns a short
block. Layer 1 then calls `best_fit` again on *all* cores held by ≤1 job and takes the lowest run, 0-11. It does not keep
the 9 free cores and top up from the next layer. The third job does the same at layer 2. Every shiki job overlapping
another one shares 0-11 while 9 usable cores idle (21 usable after the 5-core reserve). Gates on shiki ran beside ≥2
slot jobs in 83 % of samples.

Gate cpu/wall against the pin (ops.db `jobs`, 12-11 22Z..): keke 3.37 (pin 4, so 84-90 %), mei 3.89 (pin 6, 65 %),
shiki 4.92 (pin 12, **shared**), CI 7.9-8.8 (pin 12, 73 %). **These numbers explain the 3.7-4.6 cpu/wall: it is the pin.**

## 3. Timelines

### CI gate on mei, `ci-gate-458f0910e-1797093389` (L slot, cpus 0-7,24-27; 1732 s; 15719 cpu-s)

Every step is serial. Critical path = the whole list:

| step | s | what it waits on | parallelism inside |
|---|---|---|---|
| prechecks | ~14 | - | serial scripts |
| clippy --workspace | 55 | prechecks | cargo, 12 jobs |
| products (`so/total`) | 235 | clippy | inner path early-data 34, cargo-libc 48, libc-archive 149 (incl. trace-at-build 48, waits on early-cargo-ld 95), link 4; early-cargo-ldconfig 69 / libresolv 17 / libm 19+26 run beside it |
| test build (`test` profile) | 147 | products | cargo |
| nextest pass 1 | 824 | test build | 24 threads ("2/1 per CPU" of 12); 7938 tests, **17 344 test-s, 21.0 threads busy on average** |
| doc tests | 43 | pass 1 | |
| native pass (setup + copies + scan + nextest) | 202 | doc | 4910 tests, 3636 test-s, 19 threads avg |
| test-sets, interposed (3), conformance, native-examples, rust-dylib, symgap | 198 | previous | each serial |
| validation self-tests | 12 | `xtask test` | serial |

Pass 1 slowest tests (`ci-nextest1.txt`): xtask `network_headers_pass_header_check` 516 s. It runs three independent
scripts in one test: `header_check.py`, `h2ph.py --self-test`, `s12.py`. Then locale `generated_root_collation…en_us`
396, xtask `header_check_cache_follows_its_inputs` 322, `sym_getpass_bound` 307, `init_prefixed_interpreter_trace…` 281,
`deb_manifest coexist_packages…` 273, locale charmaps 256 / ctype 251 / legacy codesets 221, the 4 iconv codespace
shards 192-199. Those are the 13 SLOW tests (>180 s), 3603 test-s together. Tests ≥ 60 s: 48 tests, 6982 test-s (40 %).
Slowest binaries by summed test-s: xtask 2775 (920 tests), niji-locale::reference 2349 (30), boundary
s10_math_symbols 1763 (183), products::runtime 1258, products::image 942, niji-math 732, deb_manifest 504.
Variance across the last 10 green CI gates (`ci-history.txt`): pass 1 is 644-944 s, total 1420-1832 s.

### Agent gates (step logs `target/affected-steps/*.log`: birth = start, mtime = end)

`affected --run` runs **2 steps at a time** (`step_slots`: one per 12 free CPUs, at least two). Each step's nextest
gets all the pin's threads (slots exports `NEXTEST_TEST_THREADS=cores`).

| gate | host, pin | wall | critical path | idle / serial stretches |
|---|---|---|---|---|
| strptime-parse-gate4 | mei, 6 cores | 727 s | products 249 → (gap 74 s, 0 steps: native set-up) → locale (products targets) 217 → tail 75 | 66 s with 0 steps, 175 s with 1 |
| trust-report-gate2 | shiki, 12 shared | 1621 s | products 268 → … → math (products targets) 258 (started +861) → math (native) 388 → serial tail 114 (conformance 53, fuzz-check 33, static 28) | 264 s with 1 step, 115 s with 0 |
| headers-map-anon-gate | keke, 4 cores | 1832 s | **xtask tests that run no products 1720 s** (beside products 619 s) | step logs overwritten; the same shape in headers-alias-kernel-spelling-gate (n1): xtask 905 s alone for 303 s |
| trust-verdict-gate4 (gate log only) | mei, 6 | 1125 s | xtask tests 379 + test -p xtask 392 + boundary native 231 | |

## 4. Proposals, ranked by minutes saved per effort

Baseline: CI ~29 min gate (train ~30), agent medians keke 32.2, mei 22.8, shiki 26.4 min.

| # | change (each its own story) | saves | sure | size | what could stop being caught / evidence nothing is lost |
|---|---|---|---|---|---|
| P1 | **slots-pin layering**: keep the cores of the emptier layers and top up from the next layer only (ops) | shiki agent ~6-10 min when ≥2 jobs run (83 % of gate time) | defect measured; minutes estimated | S | nothing: same tests, same builds; only placement changes |
| P2 | **keke tps 4 → 8** (`~/slots/threads`; keep N×tps ≤ 55 usable, e.g. N=6). RAM (76 GB, gate peak 8-17 GB) is keke's real bound | keke agent 32 → ~18-20 min | estimated (pin 84-90 % busy, host 23 % busy) | XS | nothing: same tests. Risk: memory with 2× test threads. Check mem_peak on the first 10 gates |
| P3 | **mei agent pin 6 → 12** (tps 12 changes L to 24 too, so CI moves with it; the allowed set is 32 threads, so the CI L of 24 needs P1 placement) | mei agent 22.8 → ~15 min; CI see P5 | estimated | XS config + P1 | nothing |
| P4 | **affected step order and tail**: start static / fuzz-check (no products needed) beside products instead of last; order the bounded steps longest chain first (math products → math native on shiki started at +861 s); find the 74 s zero-step native set-up gap on mei | 1-4 min per agent gate (shiki 1621 → ~1480 s, 2-slot floor 1484; mei tail 75 s) | modelled from timelines | S-M (xtask) | nothing: same steps, other order. Plants via `cargo xtask plants` on the scheduler |
| P5 | **CI on 24 cores** (L of 2×12) with the current serial shape | 1732 → ~1150 s (~10 min) | estimated: 15 719 cpu-s; pass 1 bound by 21/24 threads; floor 516 s single test | XS config, needs P1 | nothing |
| P6 | **CI overlap**: run doc, native pass, test-sets, interposed, conformance, rust-dylib (443 s serial, all need only products) beside pass 1; clippy beside products; test build beside products if the target-dir lock allows (unknown: products' cargo builds share `target/`?) | at 12 cores ≤ 7 min (CPU floor 15 719/12 = 1310 s); at 24 cores with P5: ~800-900 s total | estimated | M (xtask test) | same tests against the same build; risk: count/timing-bound tests under more load. Run the WARN/COUNT tests' bounds check |
| P7 | **split the long single tests**: s12 network headers into its 3 scripts; locale collation en_US; the 4 locale reference generators; xtask header-cache test | needed to go below ~15 min CI: floor 516 → ~400 s (next: getpass 307). keke agent: xtask binary is the critical path | estimated | S each | nothing if each part keeps its asserts; plants on each split test |

Halving CI (29 → ~14.5 min) needs P1 + P5 + P6 + P7 (model ~800-900 s). P5 alone gives ~19 min. Agent gates: P1 + P2 +
P3 halve keke and mei on CPU-bound runs (estimated). P4 trims 5-10 %. GATE-HALF-REPEATED-TESTS owns the 3770 tests the
native pass repeats (188 s CI). GATE-HALF-BUILD-REUSE owns products/test-build reuse.

Not proposed (no evidence yet): more nextest threads per CPU. Pass 1 already keeps 21 of 24 threads busy, and the pin,
not the thread count, is the limit.

## 4b. Coordinator follow-ups (note of 17:22Z; P1 is now SLOTS-PIN-SPREAD)

**(a) What a bigger CI pin buys, and why it gets 12.** The CI gate is an L job, 2 × tps = 2 × 6 = 12 threads. mei has
48 threads, but `~/slots/allowed` (the owner's thermal cpuset) leaves 32 = 16 physical cores; cpu c and c+24 are
siblings. slots-pin best-fit often packs the 12 threads onto HT pairs. A natural experiment over 149 green CI gates
since 12-08 (`bin/pinwall.py`: CLAIMS pin, joined to the ops.db wall):

| physical cores in the 12-thread pin | n | wall median (min) | cpu/wall |
|---|---|---|---|
| 6 | 7 | 30.3 | 9.5 |
| 8 (e.g. 0-7,24-27) | 49 | 27.1 | 8.7 |
| 10 | 72 | 25.0 | 8.6 |
| 11 | 17 | 19.7 | 8.4 |

The commits differ, so this is confounded, but the trend is monotonic. **P5a (new, XS, ops): place the CI L job on 12
distinct physical cores**: about 27 → ~21 min, estimated from the 10- and 11-core rows. P5 (24 threads = 12 cores × 2)
comes next. Pass 1 keeps 21 of 24 threads busy, so it scales with cores until the 516 s single test bounds it. Going
past 32 threads on mei needs the owner's thermal ruling on `allowed` (RULING NEEDED; gain: CI below ~15 min with
P6/P7).

**(b) Serial steps that can run side by side once there are cores.** These depend only on products: doc tests 43, native
pass 202, test-sets 45, interposed 42, conformance 32, native-examples 6, rust-dylib 72, symgap 2. That is 443 s, all
able to run beside pass 1. clippy (55) does not need products and can run beside products. The validation self-tests
(12) need nothing. The test build (147) needs the sources only. It can overlap products if cargo's `target/` lock is not
shared with products' cargo builds; that is unverified, and GATE-HALF-BUILD-REUSE should confirm it. On 12 threads the
gate is CPU-bound (15 719 cpu-s), so overlap only pays with P5a/P5. At 24 threads the model's critical path is
prechecks 14 + products ~200 + test build ~90 + pass 1 ~560 ≈ 870 s (estimated).

**(c) The long tail of pass 1.** Its CPU floor on 24 threads is 17 344 / 24 = 723 s; it took 824 s. The run ends on
long tests that started late: the last finisher (#7938) is `init_prefixed_interpreter_trace…` at 281 s, #7924 is
locale charmaps at 256 s, and #7935 is iconv charmaps at 145 s. nextest starts tests in binary order, so the long
tests of products::image, products::text and locale::reference start last. **P8 (new, S): start the SLOW tests first**
(a nextest per-test priority, if the installed version has it; else split them into a binary that sorts first). It saves
up to ~100 s of pass 1 on CI (estimated), and the same tests run. The binaries that bound the tail are xtask (2775 test-s;
the 516 + 322 s header tests), locale::reference (2349 test-s in 30 tests, 4 of them over 220 s) and products::runtime
(the 4 iconv shards at 192-199 s, already split).

## 5. Sources

Logs (copied to `~/w/.scratch/GATE-HALF-CRITICAL-PATH/logs/`): mei `~/logs/ci-gate-458f0910e-1797093389{,.affected}.log`,
`~/logs/strptime-parse-gate4.log`, `~/w/s1/target/affected{.log,-steps/}`, `~/logs/trust-verdict-gate4.log`; shiki
`~/logs/trust-report-gate2.log`, `~/w/sh4/target/affected{.log,-steps/}`, `~/logs/trust-verdict-2-gate.log`; keke
`~/logs/headers-map-anon-gate.log`, `~/logs/headers-alias-kernel-spelling-gate.log`, `~/w/n1/target/affected-steps/`;
`~/CLAIMS` and `~/slots/{N,threads,allowed,pins,state}` on all three. Last 12 CI gate logs on mei.

Queries (chisato `sqlite3 -readonly ~/state/ops.db`): jobs by host/kind since 12-11 22Z (wall, cpu_tree_s/wall_s,
mem_peak); the `metrics` keys cpu_busy_pct, load1, psi_cpu_some_avg60, psi_io_full_avg60 and slots_running over that
window, plus slots_running joined to gate job intervals.

Scripts (scratch `bin/`): nx.py (nextest per-test and per-binary sums), timeline.py (step concurrency from step-log
birth/mtime), steps.sh, percpu.sh, cisteps.sh, hostload.py. Outputs: ci-nextest{1,2}.txt, *.timeline.txt,
hostload.txt, percpu-*.txt, ci-history.txt.

Also `bin/pinwall.py` (CLAIMS START lines of ci-gate jobs on mei, joined to ops.db `jobs` wall). Next step: the coordinator turns P2-P8 and P5a into change stories (P1 is SLOTS-PIN-SPREAD; P3 and P5 depend on it; P5a is the cheapest CI gain).
