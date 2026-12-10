# BOUNDARY-TEST-REACH-2: do the `names` and section-reach rules select tests that reach the change?

Branch `task/boundary-test-reach-2` (this note and the measurement tools only; no selection change). Kind: planning,
ruling #9714. Measurement job: keke `boundary-test-reach-2-measure4`, role n3, on next f05720426 plus the
instrumentation (local branch `measure/boundary-test-reach-2`, never pushed; tools in `handoff/boundary-test-reach-2/`).

## Decision rule (stated before measuring, from BOUNDARY-TEST-REACH)
A narrowing of a rule is worth a ruling only if the targets it selects that do not reach the change hold **≥ 30% of
the tests step-min of the sample**, and a file-level rule (not per-function) would have kept every target that does
reach it. Otherwise the rule stays. Unit of reach: the **file** (any function of the changed file runs). A file-level
rule can only drop a target that reaches none of the file's functions, so per-function reach could not change the
verdict of a file-level narrowing.

## Method (runs the tests: a counter in every function, not coverage instrumentation)
* **Sample**: the four files the brief names (boundary `thread.rs`, `heap.rs`, `caller_alloc.rs`, legacy
  `stdio_compat.rs`) plus two section-reach-heavy files from the GATE-TREND-1210 replays: boundary `stdio.rs`
  (22.9 section-reach step-min per gate, the largest after the top three) and rt `thread.rs` (16.0 per gate, 2 gates).
  The first pick, boundary `ffi.rs`, was dropped: it has one Rust function body; the rest is `extern` declarations,
  which no in-function counter can observe.
* **Counter**: a marker at the top of every non-const, non-test function body (591 functions: thread 86, heap 140,
  caller_alloc 20, stdio_compat 142, rt thread 21, stdio 182). In niji-boundary the first call in a process creates
  the empty file `/tmp/niji-reach/<tag>@<file>:<line>:<fn>` with the C layer's raw `openat`/`close` (no errno, no
  allocation, no TLS); `<tag>` is `NEXTEST_BINARY_ID` from the process's environment or its nearest ancestor's.
  legacy and rt cannot make system calls (`forbid(unsafe_code)`), so their functions set an `AtomicBool`; niji-boundary
  writes the set flags at its next marker and from a `.fini_array` entry at exit.
* **Run**: `cargo xtask affected --run --files <the six files>` inside the gate wrapper, i.e. the real Direct-tier
  machinery: 257 test targets, products built from the instrumented tree, pass 0, the native pass on libniji's
  loader and the interposed pass. Measurement-only edits on the local branch, so the run could proceed:
  `NIJI_STARTUP_DATA_TRACE=skip`, the libresolv own-data check ignores the marker statics, and broken layout
  contracts are reported but not fatal (the markers add bytes and start-up statics). Clippy and unsafe-audit were red on that
  branch (lint on the generated flag module; the `.fini_array` attribute); the steps after them still ran.
* **Selection and cost**: per file, `affected --list --tier direct --files <file>` on the uninstrumented head (thread
  162, heap 156, caller_alloc 146, stdio_compat 150, rt thread 141, stdio 160 test targets). A target is classed by
  the first reason the list prints (the same convention as GATE-TREND-1210). Step-min = CI median test-seconds of the
  binary × 0.553 (keke calibration) / 60, per gate that changes the file; "/d" weights by the file's gates per day
  over 12-07..10.

## Result (final marker list: 34,044 markers, 225 target tags; identical to the 16:30 UTC interim snapshot)
| file | fns | gates/3d | rule | selected | reached | unreached | step-min sel. | step-min unreached | share of rule |
|---|---|---|---|---|---|---|---|---|---|
| boundary thread.rs | 86 | 7 | names | 40 | 40 | 0 | 16.3 | 0.0 | 0% |
| | | | section reach | 107 | 89 | 18 | 25.0 | 5.4 | 21% |
| boundary heap.rs | 140 | 5 | names | 45 | 45 | 0 | 18.3 | 0.0 | 0% |
| | | | section reach | 101 | 85 | 16 | 22.7 | 5.3 | 23% |
| boundary caller_alloc.rs | 20 | 3 | names | 75 | 75 | 0 | 23.5 | 0.0 | 0% |
| | | | section reach | 32 | 30 | 2 | 1.0 | 0.2 | 19% |
| legacy stdio_compat.rs | 142 | 4 | names | 28 | 28 | 0 | 11.0 | 0.0 | 0% |
| | | | section reach | 110 | 95 | 15 | 24.5 | 4.2 | 17% |
| rt thread.rs | 21 | 2 | names | 34 | 33 | 1 | 14.8 | 0.0 | 0% |
| | | | section reach | 101 | 73 | 28 | 16.0 | 5.0 | 32% |
| boundary stdio.rs | 182 | 1 | names | 25 | 25 | 0 | 11.8 | 0.0 | 0% |
| | | | section reach | 110 | 97 | 13 | 22.9 | 4.1 | 18% |
| **median over files** | | | names | | | | | | **0%** |
| | | | section reach | | | | | | **20%** |

Pooled over the sample, weighted by gates/day (all selected targets: 331.2 tests step-min/day):
* **names**: 120.4 step-min/d selected, **0.0 unreached (0% of the sample)**. Matched names data (65 targets, 55.6/d),
  errno (57, 19.9/d), heap (24, 14.6/d), locale, tb, native, fork, ...: **every target selected through them ran a
  function of the changed file.** The one unreached names target is `niji-ld::tls` (rt thread.rs via `tls`, 0.02 step-min).
  Example from the brief: `niji::s12_stdio_clauses` (through `data`) reaches thread.rs, heap.rs and the others.
* **section reach**: 148.2 selected, 31.7 unreached = 21% of the rule, **10% of the sample** (upper bound, below).
* (other rules, for scale: module sections 12.8 selected, 4.0 unreached; layout 49.4, 0.0.)

**The unreached section-reach minutes are almost all a measurement gap, not over-selection.** 31.1 of the 31.7/d
come from 17 `*_products` targets (dns 8.0/d, aio 6.3, iconv_charmaps 4.4, gai_down 2.7, patterns 2.1, syslog,
nscache, fstree, process, ...) that run their C programs with `env_clear()` inside `unshare -r` user namespaces
(`support/contain.rs`). There the tag cannot be read from an ancestor, and the markers land as `untagged` (344
markers in the final list, covering all six files). These programs link libniji, whose start-up runs thread.rs and heap.rs functions in
every process, so they very likely reach. Unreached without that gap: 0.4/d, niji-ld and legacy test binaries. These do not link niji-boundary, so rt and
legacy flags cannot be written there either (a smaller gap of the same kind). So
the true unreached share of the sample is between ~0.1% and 10%.

Function level, for the record: the reaching targets run a median of 52 of thread.rs's 86 functions and 51 of
heap.rs's 140 (start-up, TLS, the allocator), but only 3 of stdio.rs's 182 and 3 of stdio_compat's 142 (q3 26 and 36).
A per-function rule could narrow stdio changes; it is not a file-level rule, and it is outside this decision.

## Verdict
**Stop: both rules stay.** names: 0% unreached. Section reach: at most 10% of the sample's tests step-min (about 0.1%
once the contained programs are counted), against a 30% bar. No narrowing is worth a ruling. The ≤37.8 and
≤26.9 wall-min/day that GATE-TREND-1210 put on these rules are tests that run the changed code. The gate's cost is
in how long those tests take (the products tests: HOT-TEXT-PRODUCTS-COST and similar), not in which tests the
selection picks. Ruling #9714's wide Direct selection is confirmed by measurement.

## Final
The job ran every step of the 257-target selection (pass 0, the products targets, the native and interposed passes,
87 conformance programs). The only failing tests were 28 in `niji::hot_text_products` (the start-up layout target,
which the markers change; layout rule, not names or section reach). The tables above are from the final list, unchanged
from the interim one. 36 of the 260 selected entries left no tagged marker: the 17 contained `*_products` targets,
`cold_bss_products`, 14 niji-ld targets and 3 niji-legacy binaries. All of these are counted as unreached above.

## Not done / open
* The contained programs' reach is inferred, not observed. To observe it, tag by process group or pass the tag as an
  argument. Not needed for this verdict, since the upper bound already decides it.
* Per-function narrowing for stdio-like files (few functions per target) is a different question: a rule from a
  committed function→test map. Not proposed. It would need its own measurement of map upkeep cost.

## Reproduce
`python3 handoff/boundary-test-reach-2/instrument.py <worktree> <fns.tsv>` inserts the markers and writes the rt
and legacy flag modules. Then copy `handoff/boundary-test-reach-2/reach.rs` to `crates/boundary/src/`, add
`pub mod reach;` to the niji-boundary, niji-rt and niji-legacy `lib.rs`, and apply the three measurement-only edits
under Method. Run the six files' `affected --run --files` inside the gate wrapper with `/tmp/niji-reach` created
first, and list that directory before the gate's private `/tmp` goes away. Cost: products about 12 min, tests about
55 min on keke.

## Handoff
* Decision in force: ruling #9714's wide Direct selection stays. This measurement finds no narrowing of the `names`
  or section-reach rules that the 30% bar allows. RULING NEEDED: none.
* Do not redo: the file-level reach of these six files. A re-measure is only worth it for a file whose rule mix
  differs (a file with many C entries and few start-up paths), and should first close the tag gap: tag by process
  group, or let contained programs inherit the tag.
* Next: the gate trend's selection-side causes are now measured (GATE-TREND-1210 rows 2 and 4: right). What remains
  is per-test cost (HOT-TEXT-PRODUCTS-COST, the contained products tests) and the xtask-suite rows (XTASK-DOC-READERS).
