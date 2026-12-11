# TOOLING-EVAL: established open-source tools against the bespoke tooling they could replace

Story TOOLING-EVAL (planning, 2026-12-11). Premise (owner 12-11): "We've been building a lot of bespoke tooling. Are
there any open source products that we can use that will help us here?" Every number below was measured on keke (Zen 1,
4-core slots, 2-core for the light jobs) by the jobs named in the last section. Scripts and raw outputs: chisato
`~/w/.scratch/TOOLING-EVAL/bin/`, keke `~/work/TOOLING-EVAL/out/`. Trees: current next 1ff4cfa16 (role r4) for every
tool except cargo-mutants and dylint, which ran on the commits their comparison data belongs to (below).

**Versions.** The online version and licence lookup was refused (see the hand-back); the versions are those the
tools reported after installation, the licences are the projects' published ones and were not re-checked here.

| tool | version run | licence | how obtained |
|---|---|---|---|
| cargo-mutants | 27.1.0 (already installed on keke) | MIT | cargo install |
| Valgrind (Callgrind) | 3.22.0 (Ubuntu 24.04 package, unpacked unprivileged) | GPL-2.0 (a tool, not linked) | apt-get download + dpkg -x |
| iai-callgrind-runner / gungraun-runner | 0.16.2 / 0.20.1 (gungraun is the renamed project) | Apache-2.0 or MIT | cargo install (both built) |
| rust-code-analysis-cli | 0.0.25 (the newest the registry served) | MPL-2.0 | cargo install |
| cargo-dylint + dylint-link | 6.5.0; lint template pins nightly-2026-10-01 | MIT or Apache-2.0 | cargo install |
| jscpd | 5.4.3 (Node 22) | MIT | npm |
| PMD CPD | 7.30.0 (Temurin JRE 21) | BSD-style | release zip |
| sccache | 0.7.7 (Ubuntu package already on keke) | Apache-2.0 | system |

## Decision rules (set before measuring)

* **Replace** a bespoke tool when the candidate finds at least what ours finds on the same input, at no more run time
  per gate or story, and leaves us less code to maintain than it adds (setup, pins, glue).
* **Adopt beside** when it finds things ours does not (a real gap) at a cost we can place off the gate path, without
  retiring ours.
* **Reject** otherwise. An unmeasured cost counts as unknown, not zero.

## 1. cargo-mutants against hand-written plants (`cargo xtask plants`, 4,483 lines in xtask/src/plants*)

Replayed two landed stories on their own merge commits with the plants' own test commands
(`cargo mutants --in-diff <story diff> -p <crate> -- <plants' cargo test args>`):

| story | hand plants (caught) | plants job wall | mutants generated | mutants run | caught | missed | timeout | unviable | wall |
|---|---|---|---|---|---|---|---|---|---|
| UNWIND-EXIT-COST-2 (crates/rt/src/unwind.rs) | 7 (7) | 766 s (mei) / 1,310 s (keke) | 42 | 42 | 31 | 2 | 2 | 7 | 4,634 s (77 min) |
| CI-INSTR-REBUILDS (xtask/src/so.rs) | 11 (9 + 2 WARN-NO-MSG) | 1,702 s (mei) | 85 | 11 of the 29 in shard 0/3 (stopped for time) | 11 | 0 | 0 | 0 | 2,468 s for baseline (231 s) + 11 |

* Cost: each mutant is a full incremental rebuild of the crate: 108 s a mutant on average for niji-rt (timeouts included), 203 s for xtask, the same unit cost as a plant; the
  baseline was 87 s build. A test that hangs on a mutant costs the full `--timeout` (600 s, the plants rule). So a story
  diff costs several times its plants job: the unwind replay took 4,632 s against its plants jobs' 766 s (mei) and 1,310 s (keke), 3.5 to 6 times.
* Coverage of the hand plants (unwind story, by site): 1 of 7 has an exact generated twin (`cie-kept-any-address` =
  "replace match guard with true", line 398); 1 is at the same operator site with another operator (`<=` at 664); 2 are
  reached only by "delete match arm" (1038, 1047); 3 only by "replace the whole function" (`search` 343/344, `walk`
  1376). cargo-mutants has no operator for the data-flow plants (a wrong field offset, a stale row, a swap dropped).
* What it found that the plants did not: surviving mutants (listed in `out/mutants/*/mutants.out/missed.txt`), e.g.
  `replace < with <= in Object::scan` (360) and `replace match guard at == addr with false in cie_kept` (398), plus
  mutants that hang the tests (TIMEOUT). Each is a test gap or an equivalent mutant; a reviewer must judge which.
* Scale: the whole workspace has 98,491 mutants (`--list`, 44 s): a full run is out of reach; only `--in-diff` is usable.
* What it cannot do: it runs `cargo test` (or nextest) only (its documented design; not measured here). A plant whose
  command builds the products and runs the C-ABI tests (`cargo xtask so`, conformance, the layout checks: most libc
  plants) has no cargo-mutants form. Our C and assembly sources (csys) are not mutated.

**Recommendation: adopt beside, off the gate path.** It does not replace the plants (1 of 7 exact, no product-level
commands, 3.5 to 6 times the cost), but it finds untested sites the author's plants did not think of. Brief
`MUTANTS-IN-DIFF-ADVISORY`.

## 2. Callgrind (and iai-callgrind / gungraun) against startup-pair, execcount and the per-call counts

One probe (`percall.c`: N calls of strlen on 64 bytes) built three ways (libniji dynamic with bench.rs's own link line,
libniji static, host glibc 2.39 dynamic); hardware `instructions:u` (7 runs) against callgrind Ir (3 runs):

| build | start-up (N=0) hw instr:u | callgrind Ir | Ir / hw | per call (N=1e6) hw | per call Ir | callgrind wall per run / native |
|---|---|---|---|---|---|---|
| glibc dynamic | 115,397..115,444 | 132,828 x3 | 1.151 | 33.000 | 33.000 | ~125x (start), ~85x (loop) |
| libniji dynamic | 129,617..129,627 | 153,082 x3 | 1.181 | 33.000 | 33.000 | ~120x, ~90x |
| libniji static | 2,896 x7 | 3,149 x3 | 1.087 | 33.000 | 33.000 | ~70x, ~75x |

* Per-call counts: identical to the hardware count to the third decimal on all three builds. Our counter rows are
  already deterministic (static start-up: 0 spread; dynamic: 0.04% spread over 7 runs), so callgrind adds no
  determinism there.
* Start-up counts: callgrind's Ir is 9 to 18% above the hardware count, by a different amount per build (the
  libniji/glibc start-up ratio reads 1.152 under callgrind against 1.123 on hardware). Valgrind starts the program in
  its own environment, so it measures a start-up the user never runs. It cannot count kernel instructions or page
  faults at all (it runs user code only), which `startup_kinstr_c` and the fault rows need.
* Attribution: callgrind names functions with exact counts (perf's sampling put 0% on the 3-instruction Rust wrapper
  callgrind counts at 3 Ir per call), but under another alias than perf (`__GI_strlen` + `strz.rs:strlen` against
  `niji_machine_strlen`): reading it needs our symbol map. Memcheck ran the libniji dynamic start clean (0 errors).
* iai-callgrind 0.16.2 and its renamed successor gungraun 0.20.1 install and build. They are harnesses for Rust
  benchmarks (`cargo bench` of Rust functions or binaries) on top of callgrind: our rows are C programs run against two
  C libraries, so adopting them means rewriting the bench harness for no new measurement.

**Recommendation: reject as a replacement; keep callgrind as an ad-hoc profiler** (STARTUP-STRUCTURE-REVIEW already
used it). No brief: valgrind 3.22 unpacks unprivileged on a build host when a story needs exact per-function counts.

## 3. rust-code-analysis against measure.py's function metrics (CODE-HEALTH-BASELINE)

Both on the same copy of next (crates/ and xtask/): measure.py 70 s; rust-code-analysis-cli 77 s for 1,201 files
(47,135 function spaces, 29,056 outside test paths), no parse failure reported.

| signal | measure.py | rust-code-analysis | agreement |
|---|---|---|---|
| top 40 branchy functions (decisions > 25) | 40 | cyclomatic > 25 on all 40 | 40/40 |
| top 60 long functions (> 80 code lines) | 60 | ploc > 80 on all 60 | 60/60 |
| totals over threshold | 171 branchy, 77 long | 437 cyclomatic > 25, 156 ploc > 80 | different counting (in-file test modules, closures) |
| renamed copies, allows without reason, tier names, memo statics, unreferenced and test-only functions, long lines | yes | no | measure.py only |

**Recommendation: reject.** It confirms measure.py's function metrics independently (100/100 top rows), but covers only
that part, its counts differ in definition, and 0.0.25 is a pre-1.0 release whose maintenance this story could not
verify. Replacing ~150 lines of function finding with a dependency is not less to maintain. Useful as a one-off
cross-check for CODE-HEALTH-TOOL's thresholds (informational to that story).

## 4. dylint against the text-matching measure-sites check (PRECHECK-WASTE-CHECKS, xtask/src/waste.rs)

Prototype lint (45 lines, `lint.rs`): every path expression and method call resolved to its definition; a use of a
reader (`strz`, `strz_opt`, `strz_mut*`, `wcsz*`, `strz::len`, `CText::text_at`) is recorded with its enclosing item.
Run on the precheck-waste-checks branch tree against its `bench/waste/measure-sites.tsv` (519 rows).

| | text check (measure-sites.tsv) | dylint prototype |
|---|---|---|
| sites (file, function, reader) | 519 | 529 (541 with strz.rs and outside boundary) |
| agree | 499 | 499 |
| only one side | 20: 15 listed with function `?` (calls inside a macro body in `s16_nameservices.rs`), 5 in `runtime.rs` (`start` x2, `publish`, `exec_stacks_at_start`) and `conv.rs` (`env_value_text`) | 30, all in `s16_nameservices.rs`: the same macro calls, one per generated function (`res_query`, `res_search`, `__res_querydomain`, ...) |
| run time | not measured separately (part of `cargo xtask static`) | 42 s cold, 15 s after touching boundary's lib.rs (4 cores) |
| setup | none | cargo-dylint install 268 s once; lint crate pinned to nightly-2026-10-01 + rustc-dev and a clippy rev; a `DYLINT_TOML` value is required: without it the driver's `cargo metadata` fails on our workspace manifests |

* The lint names the function of every generated call, which the text check cannot (it records `?`), and it finds
  a use by what it resolves to, so an alias, a re-export or a function-pointer use cannot hide a reader.
* The 5 text-only rows are code the default-feature check does not compile (the start-up paths): the lint must run
  in the product configuration too.
* Systemic gain (owner 12-10, "enforced in code (types, crate boundaries, lint)"): one semantic-check host for the
  checks we now write as text matching over Rust (measure-sites; FS-ORDER-LINT and LAB-NAMES-LINT are the same shape).

**Recommendation: adopt, replacing the text matching of measure-sites** (the site list, the reasons and the tail
rows stay). Brief `DYLINT-MEASURE-SITES`. The cost to watch is the nightly pin: a bump is a deliberate change, like
the stable pin.

## 5. jscpd and PMD CPD against measure.py's renamed-copy measure

Recall of measure.py's file pairs (its 30 renamed-copy pairs, 28 exact pairs), source paths only:

| tool, setting | run time | pairs reported | renamed pairs found | exact pairs found |
|---|---|---|---|---|
| jscpd weak, 12 lines / 50 tokens | 5.7 s | 68 | 9/30 | 13/28 |
| jscpd weak, 8 lines / 25 tokens | 4.6 s | 319 | 19/30 | 19/28 |
| jscpd weak, 6 lines / 25 tokens | 4.2 s | 559 | 27/30 | 22/28 |
| PMD CPD rust, default heap | 633 s | none: OutOfMemoryError; 16 files rejected by its Rust lexer | 0 | 0 |
| PMD CPD rust, --ignore-identifiers --ignore-literals | 610 s | none: OutOfMemoryError | 0 | 0 |
| PMD CPD rust, 12 GiB heap (`--no-fail-on-error`) | 566 s | none: OutOfMemoryError again; the same 16 files rejected | 0 | 0 |

* jscpd matches tokens as written: it has no identifier abstraction, so it finds a renamed copy only through the
  shared exact stretches inside it; to reach 27/30 it reports 559 pairs (precision not measured).
* PMD CPD has identifier and literal abstraction, but its Rust lexer rejects 16 of our files (byte and char escapes)
  and it does not finish in the default heap.

**Recommendation: reject both.** Neither finds what measure.py finds at its precision.

## 6. sccache against repeated rebuilds in gates

The workspace has no external crates (Cargo.lock: 16 packages, all ours), so a shared compiler cache can only help
when the same workspace crates are compiled in another directory with the same inputs. Rows: fresh copies of next at
two paths sharing one new local cache (the first populates, the second is the gate-shaped rebuild); workspace test
build, then the products.

| row | test build | products | total | cache hits / requests |
|---|---|---|---|---|
| plain, no sccache (cold) | 808 s | 923 s (role tree) | 1,731 s | - |
| sccache 0.7.7, CARGO_INCREMENTAL=1 set | refused at once: "increment compilation is prohibited" | | | |
| sccache, profiles' own incremental, populate | 727 s | 765 s | 1,492 s | 0 / 435 (24 cacheable) |
| sccache, same, second copy at another path | 766 s | 776 s | 1,542 s | **0** / 435 (24 cacheable) |
| sccache, CARGO_INCREMENTAL=0, populate | 739 s | 782 s | 1,521 s | 0 / 435 (24 cacheable) |
| sccache, same, second copy at another path | 769 s | 749 s | 1,518 s | **0** / 435 (24 cacheable) |

* Setting `CARGO_INCREMENTAL=1` also changed the product build enough to break a layout contract (WINDOW-BIN-BYTES);
  products must keep the profiles' own settings.
* Of the 391 compiler calls of the workspace test build, 366 are not cacheable by crate type (test and binary
  targets) and 3 for other reasons; of the product build's 44, 42. The 24 cacheable ones all missed in the second
  copy: the cache key includes the build directory, so two copies at different paths never share an entry. The plain
  row ran in another job beside these and is only indicative; the populate/second pairs ran under the same load, and
  differ by +3% and -0.2%.
* Story gates build in their warm role tree, where cargo's own fingerprints already skip unchanged crates, and the
  gate-time trend's measured cause is test selection, not compilation (handoff/gate-trend-1210.md).

**Recommendation: reject.** At most 24 of 435 compiles could ever hit, none did across paths, and the rebuild took as
long as the first build.

## 7. cargo-pgo

Note only, as the brief says: BUILD-PGO-BOLT-PROBE uses it; not evaluated here.

## Summary

| candidate | replaces | verdict | the deciding numbers |
|---|---|---|---|
| cargo-mutants | plants | adopt beside, off the gate | 1/7 plants exact; 42-85 mutants a story at ~95 s each; finds survivors |
| Callgrind / gungraun | startup-pair, execcount, per-call counts | reject (ad-hoc profiler only) | per call equal; start-up +9..18% off the real start; no kernel or fault counts; 70-125x slower |
| rust-code-analysis | measure.py function metrics | reject | 100/100 agreement, covers one signal of eight, pre-1.0 |
| dylint | waste.rs measure-sites text matching | adopt, replacing the text scan | 499/519 agree; names 15 `?` sites; 5 need the product configuration; 15-42 s; nightly pin |
| jscpd / PMD CPD | renamed-copy measure | reject | jscpd 27/30 only at 559 pairs; CPD fails on our Rust |
| sccache | rebuilds in gates | reject | 24 of 435 compiles cacheable, 0 hits across paths, rebuild as slow as the first |
