# GATE-HALF-BUILD-REUSE: compile and product work a gate repeats (findings only)

Branch `task/gate-half-build-reuse`, base and measured head `458f0910e` (next, train 1284's tip). Planning story: no
code, gate, xtask, CI or ops change. All numbers below are from the logs, queries and the one measurement job named in
"Sources"; "measured" means read from those, "estimated" means derived and labelled.

## Answer in one paragraph

On the CI gate (train 1284, 1718 s of steps), compiling takes about 480 s of the critical path: clippy 54.7 s, the
product cargo builds about 84 s of `so/total` 234.9 s (the other ~150 s is product work: trace-at-build and the
archive rewrite), the test build 147 s, doctests 38 s, native copies 5.5 s, plus rust-dylib's compile inside its 72 s.
The CI target directory is already reused between trains and cargo's reuse there is exact (it rebuilds the changed
crates and their dependents, nothing else), except after a red train. **Most of the CI's compile is new work**: in 178
of 202 merges since 12-08 (88%) the base crates (kernel, rt, mem, core or Cargo.lock) moved between the story's base and
the train's base, so a cache filled by agent gates could serve the CI in at most 7-12% of trains. Build reuse alone
cannot halve the gate. The reuse that pays comes from four duplicates and gaps: (1) the native pass's interpreter
(`target/product/ld-native`) recompiles the loader's whole dependency closure, with the same flags as `ld-pie`, because
`NIJI_PREFIX` is a compile-time input of one crate; (2) the product cache never stores in an agent gate, because its read
watcher counts every process's opens, the tests' included; (3) after a red train the CI tree flips back and rebuilds
everything; (4) rust-dylib recompiles unchanged rlibs with the pinned toolchain every gate.

## 1. Every compile of a gate (CI gate 458f0910e on mei; my cold replica of it on mei:~/w/s1)

Profiles: `test`/`dev` (target/debug; niji, niji-boundary, niji-math, xtask at opt-level 2 with debug assertions),
`fast` (products: thin LTO, 16 CGUs, product flags + path remap). CI sets `CARGO_INCREMENTAL=0` (ops/ci.py `job_cmd` and
`gate_cmd`), so there is no incremental compilation on CI at all; reuse is per crate unit by cargo's fingerprint.

| Step (CI log) | What compiles | Profile, target dir, flags/features | CI s (warm, train 1284) | Cold replica unit-s* |
|---|---|---|---|---|
| clippy-workspace | 13 workspace crates, `--all-targets --all-features` | dev check, target/debug | 54.7 | 172 (337 units, 38 s wall) |
| so/cargo-libc | kernel, mem, rt, niji, math, abi, legacy, ld, boundary[runtime], libc-so | fast, target/product | 47.7 | (102 unit-s for all product/fast) |
| so/cargo-libm, so/cargo-libresolv | boundary[libm] + libm-so; boundary[libresolv] + libresolv-so | fast, target/product | 19.4, 16.8 | in the 102 |
| so/early-cargo-ld (side thread) | kernel..legacy again, boundary[ld], ld-so | fast, target/product/ld-pie, `-Crelocation-model=pie -Ccodegen-units=1` | 94.6 | 191 for all of ld-pie |
| so/early-cargo-ldconfig, -localedef (side thread) | boundary[ld,ldconfig,localedef], niji-locale, ldconfig-bin; localedef-bin | same ld-pie dir and flags | 68.6, 11.1 | in the 191 |
| products total | the above + trace + archive | | so/total 234.9 | so/total 245.6 (cold) |
| tests-nextest (build part) | every workspace lib + test harnesses, `selftest` features | test, target/debug | 147 (`Finished` 2m27s) | 187 s wall (`Finished` 3m07s); harness units 757 unit-s, libs 675 |
| beside nextest: native interpreter (GATE-VARIANT-BUILD-OVERLAP) | kernel, mem, rt, niji, math, abi, legacy, ld[NIJI_PREFIX], boundary[ld], ld-so | fast, **target/product/ld-native**, same pie/cgu=1 flags as ld-pie | hidden in the 973 s step | **1807 unit-s** (niji 689, legacy 324, math 316, ld 272, rt 81, kernel 67) |
| tests-doc | doctests of the workspace | test | 38.4 of 43.0 | step 7.7 s (cold, after nextest) |
| tests-native-copies | the copied test targets | test | 5.5 | |
| test-sets | boundary[ld], boundary[portable-scan], math[fastpath-stats], native[dylib], niji-fuzz | test | built before the step (`Finished` 0.01 s) | in the test phase |
| rust-dylib | clippy of native[dylib]; 7 rustc commands per ABI version (lr1 and lr999-test) with the pinned 1.99 toolchain, not cargo | its own dirs under target/niji/rust* | 72.0 (compile + run) | |

*unit-s: sum of each rustc process's wall time from a `RUSTC_WRAPPER` log, in a slot of 6 CPUs (12 test threads) while
nextest ran beside some units, so contended units read long (niji's 689 s at cgu=1 ran during the nextest run). Use
them to rank units, not as CI wall time.

**Duplicates (the same inputs built twice under different names, directories or profiles):**

* **D1, ld-native = ld-pie for 7 crates.** `xtask/src/so/ld.rs` (`native_ld_cargo`, `build_native_ld`) builds
  `LD_BUILD` with `subdir: "ld-native"` and `NIJI_PREFIX` set. Only `crates/ld/src/search.rs` (niji-ld) reads
  `NIJI_PREFIX` (grep of `crates/`), so niji-kernel, niji-mem, niji-rt, niji, niji-math, niji-abi and niji-legacy are built
  with identical rustc inputs in both directories. In the cold replica that is 1513 of ld-native's 1807 unit-s. The
  directory was split on purpose (finding #6821: a shared directory thrashes niji-ld, boundary and ld-so between the
  two prefixes), so the fix is to make the prefix link-time data (proposal P1), not to share the directory.
* **D2, the post-red flip.** The CI has one target directory and cargo keeps one copy of each unit. Train 1283 (red,
  WRITERS-VERITY-3) built its tree; train 1284 (HEADERS-MAP-ANON: a header and spec tables, no crate) went back to
  base fee350c61 + the story, so all 13 crates were rebuilt: test build 147 s, clippy 54 s, cargo-libc 47.7 s, ld
  94.6 s, the same as a cold build (cold replica: cargo-libc 46.9 s, ld 83.2 s). 38 of 184 trains since 12-08 were red
  (21%), and every one is followed by such a flip, as large as the red story's crate changes.
* **D3, rust-dylib's two ABI versions.** lr1 and lr999-test compile the same crate sources with the same pinned
  toolchain; they differ in `NIJI_RUST_ABI` (read when niji_native links as a dylib). Neither is cached between gates.
  Their split of the 72 s was not measured (no wrapper reaches rustc run directly).
* **Not duplicates** (checked): libc/libm/libresolv build niji-boundary with different features (runtime, libm,
  libresolv); ldconfig and localedef already share boundary[ld,ldconfig,localedef]; the test profile differs from
  `fast` on purpose (opt-level 2 with debug assertions and overflow checks, the `selftest` features); clippy's check
  units are metadata only.

## 2. Across gates

| Question | Answer | Evidence |
|---|---|---|
| Is the CI target dir reused between trains? | Yes: `~/w/ci-z/target` on mei's zram persists; each gate clears only test-scratch, tmp, niji, niji-test | ops/ci.py `gate_cmd` |
| Incremental builds on CI | Off (`CARGO_INCREMENTAL=0` in job_cmd and inside the gate, WRITE-DIET-CI: 31 GB of incremental cache had filled the RAM disk); hit rate not applicable | ops/ci.py |
| Is cargo's reuse on CI exact? | Yes for green-after-green: the crates rebuilt in the test profile are the changed crates and their dependents (11 of 15 consecutive pairs checked against `git diff`; the other 4 had red tips not on GitHub, `not our ref`) | `rebuilt.sh` table below |
| Products cache on CI | Off by design under `NIJI_TRAIN` (`xtask/src/so_cache.rs:74`, "so: product cache off" in every CI gate log) | CI logs |
| Products cache on ci-instr (keke) | 7 hits of the last 60 runs (12%); a hit costs 2-4 s, a miss 200-853 s; 22 of 60 misses stored nothing | keke ~/logs/ci-instr-*.log |
| Products cache in agent gates | A miss stores nothing when tests run beside the build. The read watcher (`tools/so_reads.py`: fanotify on every tree directory, "an open by any process") counts the tests' opens. keke n1, 17:06: "product cache: not stored: the build read 1401 tree file(s) outside the product cache key: .changed.abi, ... .config/nextest.toml, bench/budgets.tsv, bench/c/cbench_aio.c" (nextest's and the bench tests' files, not the build's). The trace cache fails the same way ("trace cache: not stored: ... 1285 tree file(s)") | role affected.logs on keke n1, mei s1, shiki sh4 |
| Target dir between gate and gate2 | Same role, kept: cargo rebuilds only the fix's crates; the products are rebuilt in full (above), 245 s cold on mei, 618.8 s in keke's 4-CPU HEADERS-MAP-ANON gate | keke ~/logs/headers-map-anon-gate.log |
| CI tree = the agent's gated tree? | 6 of 202 merges since 12-08 (merge tree = story head tree); 196 differ, typically in crates/ and xtask/ | `merges.sh` |
| Could agent-built units serve the CI? | Rarely: 178 of 202 merges (88%) moved kernel/rt/mem/core or Cargo.lock between story base and train base (every other crate depends on them); only 15 (7%) moved no compiled input | `basemove.sh` |
| How often are there second builds per story? | Since 12-09: 145 agent gates, 51 gate2+, 262 plants runs, 112 counts runs, 119 ci-instr; each builds products in a role | ops.db jobs, by label |

CI rebuild sets (test profile, from the `Compiling` lines; prev tip = what the CI target last built):

| prev..tip | crate dirs changed | rebuilt |
|---|---|---|
| bc0da3e34..0bc036954 | boundary, ld | niji-ld, boundary, products, xtask, and the test harnesses of rt, niji, math (dev-deps) |
| 277354ec7..a833bc630 | boundary, core, xtask | 11 crates (all but kernel, ld) |
| 49c51bdd3..fee350c61 | boundary, ld, xtask | 7 (ld closure) |
| 6adbedc8c (red)..458f0910e | none (headers, spec) | **all 13** (the D2 flip) |
| 4e12df252..4e12df252, ..db2184932, ..bc0da3e34 | none | none (so/total 148-154 s of product work with 0 s of cargo) |

## 3. Proposals, ranked by minutes saved per effort

Baseline: CI train wall median ~30 min (gate ~29 min), agent gate medians 22.8 (mei) to 32.2 (keke) min.

| # | Proposal | Saves (CI / agent gate) | Sure? | Size |
|---|---|---|---|---|
| P1 | Native interpreter from the ld-pie build: make `NIJI_PREFIX` link-time data (an object linked in, as BUILD-TAG-NARROW did for the build tag) and link ld-native from the ld-pie archive; drop `target/product/ld-native` | CI: 0-1 min of wall (it runs beside nextest), about 1500-1800 CPU-s per train that touches the base crates; agent: 1-4 min where the native pass is selected (4-6 CPU slots, where it competes with the tests) | compile cost measured (cold, contended); wall saving estimated | S-M |
| P2 | Product (and trace) cache stores in agent gates: count only the build's own opens, e.g. the build in its own cgroup and the watcher keeping events whose pid is in it, with an unresolvable pid counted as the build's (conservative) | agent: 3-10 min on each later product build in the role with the same key (gate2 after a test- or doc-only fix, counts, percall, a plants baseline); trace-at-build 50-68 s when only tests changed; CI: none | per-hit saving measured (mei: hit 2.5 s against 173.3 s warm-cargo miss and 245.6 s cold; keke 618.8 s); stores when alone, never beside tests: measured; how often a gate2 keeps its key: not measured, estimated 30-50% | M |
| P3 | Content-keyed rlib cache for rust-dylib's pinned-toolchain builds, keeping the dylib link, the readelf checks and the program run on every gate | CI: est. 0.5-1 min; agent: the same when selected | estimated (step 72 s, split unmeasured) | S |
| P4 | Stop the post-red flip: a per-host content-keyed unit cache for ci-z (sccache-style, local disk, rlib units only), or ops keeping the green tip's units when a train goes red | CI: ~4-5 min on a post-red train whose own change is small, ~0.5-1 min per train averaged over the 21% red rate | estimated from train 1284 (measured flip) and the red rate (measured) | M |
| P5 | Product cache under NIJI_TRAIN for the CI host's own earlier sets (RULING NEEDED: it is off by the train decision) | CI: ~2.5 min on a train with no product-input change (2 of 14 sampled), ~0.35 min averaged | estimated | S + ruling |
| N1 | Cross-host compile cache from agent gates to CI | ceiling 7-12% of trains | measured (base movement) | not proposed |

**What could stop being caught, and the evidence nothing is lost:**

* **P1.** Risk: the native interpreter pins the wrong prefix, or a non-native build gets one. The same tests run on
  the same native interpreter: the native pass runs every one of its tests under it, and `crates/ld/tests/ldso_search.rs`
  and `search_cache.rs` still test the search. Plants to require: a prefix object with the wrong prefix, and a missing
  one, each caught by the native pass. Every crate below niji-ld is built from the same inputs as now, so its code is
  the same code (D1). Equality check before landing: the native ld.so from the new path against the old one, the bytes
  outside the prefix data identical.
* **P2.** Risk: storing a set whose key misses an input. The key, the stored files' sha256 check on every hit and the
  rule "store only when every file the build opened is in the key" stay. Only foreign processes' opens are dropped.
  Plants to require: a build child (cargo, cc, gdb, a probe) opening an out-of-key file still blocks the store; a test
  process opening one does not. A process whose pid cannot be resolved counts as the build's, so a gap in attribution
  can only stop a store, never allow a wrong one.
* **P3.** Risk: the pinned-toolchain compile of a changed crate is skipped. Key on every input: the version's rustc
  command lines from `spec/abi/rust-abi.toml`, the contents of every source file in each crate's dep-info, the
  `NIJI_RUST_ABI`/`NIJI_RUST_ABI_HASH` values, and the pinned toolchain's `rustc -vV` and sysroot libraries by content.
  The link against this build's libc.so.6, the readelf checks and the program run stay on every gate, so the
  third-party command line is still proven for whatever changed. Plant: one changed native source must miss.
* **P4.** Risk: a stale unit served. A unit's key must cover: rustc's version and binary, every argument (flags,
  `--cfg` features, `-C metadata`, `--extern` paths mapped to the content of each extern rlib), every file in the
  unit's dep-info (`include_str!`/`include_bytes!` too), every env var it reads (`env!`/`option_env!`: NIJI_PREFIX,
  NIJI_RUST_ABI and the like, recorded as env-dep in dep-info), `CARGO_*` package vars, the build-script output
  (`OUT_DIR` contents and `cargo:rustc-*` lines; niji-boundary's build.rs compiles csys C with CC/AR, so CC, AR,
  CFLAGS and the C sources and headers it reads), and the target and linker config. Units that link (test harnesses,
  bins, staticlibs: 757 of the test phase's 1432 workspace unit-s in the replica) are not cacheable this way. Proof
  before adoption: a full CI gate with the cache against one without, the same tests and verdicts, and plants for an
  env-dep and a build-script input.
* **P5.** Risk: the train is the last place a tree must build from scratch; with a hit, an input missing from the key
  would ship products of an earlier tree. Hence a ruling, and P2's attribution fix first.

## Sources (logs and queries)

* CI gates: mei `~/logs/ci-gate-458f0910e-1797093389.log` and `.affected.log` (main), and the 15 before it
  (`ls -t ~/logs/ci-gate-*.affected.log | head -16`).
* Agent gate: keke `~/logs/headers-map-anon-gate.log`; role logs `target/affected.log` on keke n1, mei s1, shiki sh4.
* ci-instr: keke `~/logs/ci-instr-*.log` (last 60).
* My measurement job: **mei:gate-half-build-reuse-measure2** (`~/logs/gate-half-build-reuse-measure2.log`; per-unit
  rustc log `ghbr/rustc.tsv` in my directory on mei's RAM disk), a cold `cargo xtask clippy` + `cargo xtask test` with `NIJI_TRAIN=1`,
  `CARGO_INCREMENTAL=0` in `~/w/s1` at 458f0910e, then `cargo xtask so` twice with the cache on. The first, a miss
  with every cargo unit fresh and **nothing else running in the tree**, stored both the set and the trace ("trace
  cache stored 2c484e5c...", "product cache stored b1563559... (1715 products)"), so/total 173.3 s: that is the pure
  product work (trace, archive, links) a gate pays even when nothing compiles. The second was a hit, so/total 2.5 s.
  This is P2's control: alone, the same build stores; beside tests (the role logs above), it never does.
  An earlier start, `gate-half-build-reuse-measure`, failed in 1 s (scripts in /tmp, which `~/bin/gate` makes private).
* Scripts (chisato `~/w/.scratch/GATE-HALF-BUILD-REUSE/`): `compiles.py` (compiles per step from an
  affected.log), `rebuilt.sh` (changed crate dirs against rebuilt crates), `merges.sh` (merge tree against story head),
  `basemove.sh` (base movement), `cachestat.sh` / `cachelogs.sh` (product cache outcomes), `rustc_wrap.sh`,
  `measure_job.sh`, `units.py` (per-unit summary).
* ops.db (chisato, `sqlite3 -readonly ~/state/ops.db`): `select t.id,t.started,t.base,t.tip,t.verdict,j.label,j.wall_s
  from ci_trains t left join jobs j on j.id=t.gate_job order by t.id desc limit 14`; red rate: `select
  substr(t.started,1,10), count(*), sum(t.verdict='green'), sum(t.verdict='red') from ci_trains t where t.started >=
  '2026-12-08' group by 1`; jobs by label kind and host since 12-09 (the `case when label like ...` query).
* Code read: `xtask/src/so.rs` (ProductBuild, target dirs), `xtask/src/so/ld.rs` (ld-native), `xtask/src/so_cache.rs`
  (keys, NIJI_TRAIN), `tools/so_reads.py` (watcher), `xtask/src/rust_dylib.rs`, `Cargo.toml` profiles, the product crates'
  manifests, liella-ops `ops/ci.py` (`job_cmd`, `gate_cmd`).

## Open questions and next step

* P2's real hit rate: how many gate2/counts runs keep the product key. Measure it in P2's story, from the key text
  (`target/so-cache/set.key`) written at each run.
* rust-dylib's split between compile and run (P3): one wrapper-free timing of its rustc commands.
* Next step: the coordinator turns P1 and P2 into stories (they are independent); P5 needs the owner's ruling.
