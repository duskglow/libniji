# GATE-HALF-REPEATED-TESTS: what each test pass is for, and which repeats prove nothing new

Planning story, findings only: no gate, xtask, CI or ops change. Branch `task/gate-half-repeated-tests` from
origin/next 458f0910e. Base data: CI gate mei `~/logs/ci-gate-458f0910e-1797093389{.log,.affected.log}` (green,
FULL, 1718 s of steps). "test-s" below = the sum of nextest's per-test durations. That is the wall time of each test
process, not CPU: under the gate's oversubscription it overstates CPU (see F1).

## Correction to the premise
All 4910 tests of the second pass (tests-native-nextest) also ran in the first pass, matched by binary id and full
test name, not about 3770. Pass 2 adds no test of its own: by construction it reruns pass-1 binaries (D-X.135).
s22_threads_symbols has 204 tests (not 186). Pass 2 is 3636 test-s, 188 s of wall; pass 1 is 17344 test-s, 824 s.

## 1. What each step is for (xtask/src/main.rs `test_steps`, nextest.rs, pass2.rs; records D-X.135/137/161/167/208/218, D-4.13)

| step | what it runs | builds / libc under test | why it exists |
|---|---|---|---|
| products (so/*) | `cargo xtask so` | release products into target/niji | the subject of every products and conformance check |
| tests-nextest (pass 1) | every workspace test, nextest | debug test profile, default features; the test process is a **host-glibc** process; niji-boundary's Rust code runs in-process; products tests spawn C programs linked against target/niji | the main suite |
| tests-doc | `cargo test --workspace --doc` | debug, host process | doctests (nextest cannot run them) |
| tests-native-setup / -copies / -unchanged-scan | prefixed ld.so; copies of pass-1 binaries with PT_INTERP rewritten; binaries without niji-boundary code dropped (CI-GATE-DIET) | no new build | |
| tests-native-nextest (pass 2) | pass-1 binaries minus PASS0_ONLY, products modules not in PASS2_PRODUCTS (D-X.161), later kernel shards (D-X.167), binaries without the boundary marker | **the same binaries** started by libniji's ld.so on libniji's libc.so.6; `MALLOC_PERTURB_=165` set for the test process **and inherited by its children** (D-X.137) | the harness's start-up, heap, strings, threads, unwinding, fork run on libniji; in-process code meets libniji's thread block, heap and locale |
| test-sets | `coverage::RUNS` (e.g. niji-boundary `--features ld --lib`) | feature sets no other pass builds | code compiled only under product features |
| tests-interposed-* (+ -doc) | `nextest::INTERPOSED` targets + niji-boundary unit tests, `--features niji-boundary/export,selftest` | **different build** (export interposed in a host process) | the foreign path and `cfg(feature="export")` code (ruling #6820, D-4.13) |
| conformance | `conformance/run.sh`, all 167 C programs | static against libc.a; no MALLOC_PERTURB_ | C-level conformance |
| native-examples, rust-dylib | D-X.10 examples and dylib | builds of their own | native Rust interface |
| validation/*.sh self-tests | run before `so` | shell harness self-checks, ~12 s total | the validation tools themselves |

## 2. Tests that run more than once in one gate (this CI gate)

| binary | runs | test-s pass1 / pass2 / interposed | build difference | can the repeat catch something new? | history (1348 logs, mei 10-20.., keke 10-05.., shiki 11-17..) |
|---|---|---|---|---|---|
| niji-boundary::s10_math_symbols, 153 products-only tests (fam_*, sym_*) | 2 | 1687 / 1289 / - | none for the subject | **No.** Bodies call only `products::math_family/math_exported/math_compat` (verified by a body scan, py/bodies.py): `nm`/`readelf` (host tools) on target/niji + versions.tsv. No libniji-linked child. Pass 2 changes only the harness's own spawn, pipe read and BTreeSet building, which hundreds of other pass-2 tests also do | never failed in only one pass |
| s10_math_symbols, 5 mixed + 25 fast in-process | 2 | 76 / 57 | thread block, heap, FP state at start | yes (in-process libm calls; FP control at start-up differs) | never |
| niji-boundary::s22_threads_symbols | 2 | 488 / 306 | as above + MALLOC_PERTURB_ to children | partly. Per test: in-process `objects_roundtrip` (yes); products table (no); `conformance(&["s22_symbols"])` is the same C program 102 times per pass, serialised by run.sh's per-program flock, so most test-s is lock wait; pass 2's runs inherit MALLOC_PERTURB_ (yes, once) | never |
| niji-products::image (hot_text 45, heap_meta 11) | 2 | 942 (all 64) / 218 | harness on libniji; hot_text children `env_clear()` | kept by D-X.161 | **yes**: pass-2-only failures hot_text 14 (incl. train 1283), heap_meta 4 |
| s12_stdio_clauses, casecmp_avx2, heap_threads, small_* , strstr_find, s12_stdio_symbols, s22_threads_clauses, core_contracts, s00_conventions, s17_users_symbols ... (the other 139 binaries) | 2 | / 1772 | as above | yes by D-X.135's argument (in-process code meets libniji's thread block/heap/locale) | s03_memory_symbols 10, search_nomem 8, regex_enomem 3, as_safety 3, time_gaps_probe 2, heap_threads 1, s11_lowio_symbols 2, s20/s29/timers/syslog 1 each |
| interposed suite (heap_threads, native_v1, s03_memory_symbols, niji-boundary lib, s03_memory_clauses ...) | 3 | 156 / 64 / 64 | **export build** | yes (another build) | s03_memory_symbols 2, hot_text 5 (old interposed pass), popen_system_eintr 1 |
| conformance programs named by per-symbol tests | 1 + 2×N | step 32 s | pass 2 adds MALLOC_PERTURB_ | the first perturbed run, yes; the other N-1 runs per pass are the same program, same env | see F3 |

Failure history (the whole basis for "has it ever caught something"): every result line of every gate log on
mei, keke and shiki (`py/failhist.py`, `py/discord.py`): 1348 logs with nextest runs, 1135 with two or more runs.
**No test ever failed in pass 1 and passed in pass 2.** Every discordant result (54) is a failure in a later run of a
test that passed in an earlier one (table above). Pass-2-only failures with no pass-1 run: 4, all in one
developer log (gate-honest-metrics-xpass2.log).

**Products tests check built images, not the test binary's libc: confirmed with two exceptions.** (a) Confirmed for
products-table checks (nm/readelf/versions.tsv) and for the children of harnesses that clear the environment
(hot_text does: `env_clear()` at lines 407, 453, 494, 507, 842). (b) Not true for children that inherit the
environment. Pass 2 sets `MALLOC_PERTURB_` on the test process (pass2.rs `exec`, D-X.137) and its children inherit
it, so a libniji-linked child gets a perturbed heap in pass 2 only. That covers `products::conformance` → `sh
conformance/run.sh` → the program, unless RUN-ENV replaces the environment (not checked per program). D-X.161's
"sets nothing the children read" is not accurate. (c) hot_text's own relay is a built C oracle, not the test
binary; in pass 2 only the fork/exec/wait of the harness differs.

Train 1283 (`mei:~/logs/ci-gate-6adbedc8c-1797090512.affected.log` line 13668):
`hot_text_products::init_dynamic_startup_fault_count_does_not_depend_on_the_file_system` failed in pass 2 only:
52 vs 53 page faults, where one of the five ext2 runs read 52 (`runs [53, 53, 52, 53, 53]`). The variation is
inside one pass with the same environment, so pass 2's harness can't explain it: it is count noise that a second
run exposes again (no-flakes rule: worth explaining). It is not evidence that pass 2 sees a different libc.

## 3. Ranked proposals (minutes saved per effort)

| # | proposal | saves (CI gate) | sure | size | what could stop being caught / evidence nothing is lost |
|---|---|---|---|---|---|
| P1 | s10_math_symbols' 153 products-only tests run in pass 1 only: a test-name term in `pass1_filter`, as PASS2_SHARD0 does. Systemic form: generated `sNN_*_symbols` binaries put products-table assertions in tests named `*_products_table` (or move them to niji-products, first pass only by D-X.161) | 1289 test-s of pass 2's 3636 (35 %); wall est. 0.3-1.1 min (upper = slot share 1289/3636 × 188 s); agent gate: only when the target is selected, not measured | test-s measured; wall estimated | S (filter, ~15 lines + plant) / M (systemic) | a libniji defect in the harness's spawn + pipe read + BTreeSet path met only by these tests: the same path runs in the 30 kept s10 tests and every pass-2 test that starts a child; the subject (target/niji files, versions.tsv) is byte-identical in both passes; never failed in one pass only |
| P2 | per-symbol `conformance(&[prog])` calls: run each program once per pass (a run verdict shared across the pass's processes, keyed on run.sh's build key + environment) instead of once per test process | s22_threads_symbols ~306 test-s pass 2 + ~488 pass 1, s12_stdio_symbols, s02/s01/s11 (mostly flock wait: frees test slots); wall est. 0.3-1 min both passes; not measured | estimated | M | **RULING NEEDED**: the 100 repeated runs of a threads program are a weak stress test. s11_lowio_symbols `sym_aio_fsync*` failed in a second run only (keke merge-b37-510.log, 10-09), so repeats may catch races. Keep at least the one perturbed run in pass 2 |
| P3 | the product symbol tables (nm/readelf) written once per `so` build (next to `.products-manifest`, keyed on its checksums) and read by `products::*`, instead of `nm` of a 43 MB libc.a in every test process | both passes; alone a fam_* test takes 0.47 s wall / 0.47 CPU-s on keke (`nm libc.a` 0.33-0.88 s) against 7-15 s in the gate, so the per-process work is small and the gate figure is contention | measured alone; gate effect unknown | M | none: same assertions, same data (a stale table is refused by the manifest key) |
| F1 | not a proposal: pass 1's s10_math_symbols reports 1763 test-s for about 85 CPU-s of work (0.47 s × 183). The gate is oversubscribed: per-test durations stretch from spawned C builds and children, so test-s is the wrong cost unit for ranking. For GATE-HALF-CRITICAL-PATH: pass 1's longest single test is hot_text `init_prefixed_interpreter_trace_reads_no_host_file_and_matches_the_products_trace`, 281 s, a tail bound on pass 1 | - | measured | - | - |
| F2 | not a proposal: hot_text/heap_meta in pass 2 (218 test-s). Keep: 18 pass-2-only failures. They look like fault-count noise (train 1283: 1 of 5 runs off by one), not libc-dependent catches: an owner's look under the no-flakes rule before anyone drops them | - | - | - | - |
| F3 | not a proposal: the `conformance` step runs without MALLOC_PERTURB_, pass 2's per-symbol runs with it. If P2 lands, give the conformance step one perturbed run instead, so perturbed coverage of all 167 programs is explicit | - | - | S | - |
| F4 | keep: interposed suite (another build, ruling #6820). heap_threads' third run (58 test-s) is still unsettled (TEST-REDUNDANCY-AUDIT) | - | - | - | - |

Ceiling of this lever: pass 2 is 188 s of a ~1740 s CI gate. Dropping every pass-2 repeat that proves nothing new
(P1) and the conformance repeats (P2) gives about 1-2 min (~3-7 % of the 30 min train). Halving the gate has to
come from pass 1's tail and the build (sister stories); the repeats alone cannot get there.

## Paths (data and queries)
- Logs: mei:~/logs/ci-gate-458f0910e-1797093389.log and .affected.log; mei:~/logs/ci-gate-6adbedc8c-1797090512.affected.log
  (train 1283); every `*.log` under ~/logs on mei (1117 with nextest runs), keke (193), shiki (38).
- ops DB: `sqlite3 -readonly ~/state/ops.db "select id,verdict,gate_job,detail from ci_trains where id=1283"`;
  train verdicts since 11-24: 266 green, 48 red.
- Scripts (scratch, not committed; chisato:~/w/.scratch/GATE-HALF-REPEATED-TESTS/py): parse.py (result lines
  → TSV per run), overlap.py (per-binary overlap), bodies.py (body scan), failhist.py (run on each host with
  `ssh h 'python3 -I - $HOME/logs' < failhist.py`), discord.py, classify.py. Outputs: t458.tsv, ov12.tsv,
  fail-{mei,keke,shiki}.tsv, discord.txt.
- Probe (keke:~/w/n2, normal priority): `cargo test -p niji-boundary --test s10_math_symbols --no-run`. Products
  copied read-only from keke:~/w/ci-instr-counted-path/target/niji. Timed `--exact fam_copysign` (0.47 s) and
  `sym___sqrtl_finite` (0.11 s) under /usr/bin/time, keke load ~73 on 60 threads.

## Next step
The coordinator makes change stories of P1 (S; ruling: gate coverage, as D-X.161/167 had), P2 (ruling) and P3. Each
measures its own before/after from the next CI gates' `Summary [` lines. Do not redo: the overlap table and the
failure history (reproducible from the scripts above).
