# PRODUCTS-AREA-BINARIES: products tests into area binaries of `niji-products` (legs 1-5 of 5, merged with next after the xtask split; native filterset fix)

Branch `task/products-area-binaries` (from next f05720426). Leg 1 head: see the report json. Decision D-X.218.
Backlog #169, owner ruling #10119 ("net faster"). The measured basis is PRODUCTS-ONE-BINARY -1/-2 (do not redo).

## Decisions in force

* Package `niji-products` (`crates/products`, test-only, empty lib with `#![forbid(unsafe_code)]`), no
  `[profile.dev.package]` entry, so opt-level 0; its deps niji / niji-boundary / niji-math stay at 2.
* Area = `crates/products/tests/<area>/main.rs` + one file per former `*_products` target (module of the same name,
  content unchanged but for `#[path]` support paths `../../../core/tests/support/...`).
* Logical identity stays `(crate, target)`: a moved set is `(niji-products, <module>)`. `xtask/src/products_area.rs`
  (`AREAS` table, checked against the tree by `areas_match_the_tree`) maps it: `locate`, `nextest_term`
  (`(binary_id(niji-products::<area>) & test(/^<module>::/))`), `cargo_selection` (`--test <area>` once + modules to
  keep), `set_of_test` (failed test back to its module).
* `affected`: discovery makes one Target per module; a module file selects only its module, the area's `main.rs` all
  of its modules, a non-Rust file of another crate's `tests/` the targets whose own text names its full path
  (`build_pair("crates/core/tests/oracle/x.c")`); steps run `-p niji-products --test <area> -E 'test(/^m::/)'`
  (`with_modules`; `cargo test` fallback: `-- m::`); `FailedId::parse` maps area test names.
* `nextest::products_once_term` covers `package(niji-products)` (first pass only, as every `_products` target).
* `skip_note` names the module (`test_set(module_path!())`), not the area executable.

## Leg 1 (done): the `text` area, 20 modules, ~2.2k lines

argp, diag, env_contract, getopt, iconv, iconv_charmaps, iconv_listing, langpack, locale, monetary, printf,
printf_corpus, regex_corpus, registry, scanf, stdio, timefmt, versions, wstream, zones. None of them is in a
nextest.toml group, PASS2_PRODUCTS, LAYOUT_TESTS or longsweeps, and none uses `CARGO_CRATE_NAME`.

Counts (job `products-area-binaries-counts`, keke r5, `cargo test --no-run -p niji -p niji-math -p niji-boundary -p
niji-products --timings`, unit durations of the products test units; the host also ran this story's gate and plants,
so absolute numbers are loaded-host numbers like the before table's):

| scenario | before (PRODUCTS-ONE-BINARY, 73 targets) | after leg 1 (54 targets) |
|---|---|---|
| cold, products units | 331 unit-s | 259 unit-s (text area 5.1) |
| one product file touched (getopt) | 1.3 unit-s, 1.9 s wall | 3.9 / 3.8 unit-s, 4.4 s wall |
| `support/oracle.rs` touched | 272 unit-s, 62 units | 203 unit-s, 43 units (text area 5.0) |
| `crates/core/src/lib.rs` touched | 335 unit-s, 73 units (454 s wall) | 287 unit-s, 54 units (447 s wall) |
| products test binaries | 73 | 54 |

Slower: a one-file edit in the text area, +2.5 s (unit) / +2.5 s (wall). Faster: every helper and library change
(-69 and -48 unit-s at this leg; the 20 moved units cost ~4.6 unit-s each at opt-level 2, the area 5-8 s).

Gate: `products-area-binaries-gate-3` (keke r5, direct tier, head 5bfe7e501): rc 0; `test -p niji-products
(products targets)` 129.9 s, all 20 modules ran (23 passed, 2 skipped by their own tool checks). The tier escalates
Cargo.toml / Cargo.lock / xtask files to the train's FULL (bounded set here). Plants: `products-area-binaries-plants-4`
13 of 14 caught; area-root-none survived (with one area the unknown-file fallback selects the same set), the test now
checks the rule's reason, and `products-area-binaries-plants-5` caught it on the final head.

## Leg 2 (done, PRODUCTS-AREA-BINARIES-2, branch `task/products-area-binaries-2`): the `math` area, 12 modules, ~2.7k lines

complex_f128, complex_ld_cr, complex_ld, complex, elem_f128, elem_ld, elem, exact, special_f128, special_ld, special,
x87_nan (`_products`), from niji-math. niji-products gains dev-deps niji-math (no features) and niji-mathtools.

* `skip_note::SET` (const fn over the including copy's `module_path!()`: the `_products` module, else the crate)
  replaces `env!("CARGO_CRATE_NAME")` in verdict keys, `verdict_programs::shared_outputs` names, oracle value cache
  names and `shard::SHARDS` (`shards_of(super::skip_note::SET)`). It equals the old target name, so every cache
  key and shard count is unchanged (complex_ld_cr's `SHARDS == 20` compile-time check still holds).
* `verdict_programs.rs` reaches `verdict` as `super::verdict` (it was `crate::`, the area root in an area).
* nextest.toml: the priority terms and the special_ld/special_f128 `threads-required` override use
  `binary_id(niji-products::math) & test(/^<module>::.../)`; `pool_matches_the_nextest_config` checks those terms.
  `test_group_binaries` needed no change (no math binary is in a test group; leg 3's `privileged` group does).
* longsweeps: the retry-count row runs `--test math` with `complex_f128_products::accuracy_suite_retry_count`;
  `static_check` now reports a row whose `--test` target does not build its file (`target_mismatch`).
* Doc paths (spec/behaviour/libm-*.md, differences.d/layout.md, D-10.21, D-10.104, libm-accuracy.tsv,
  libm-fastpath-plants.md commands) point at `crates/products/tests/math/`. Generated views
  (differences-from-glibc.md, plan/07-decisions, codemap) are the train's to regenerate.
* Selection checked with `affected --list --files`: a math module selects itself, `math/main.rs` all 12,
  `crates/math/tests/support/shard.rs` the 5 including modules, `oracle/special_diff.c` `special_products` by path,
  `crates/ld/src/init.rs` no math module (the loader test now counts the math area as a math suite).
* Run time at opt-level 0 (decision rule: the area's per-module test seconds within 1.1x of opt-level 2 before):
  jobs `products-area-binaries-2-mathbefore` (12 niji-math targets at O2, cold caches) and `-mathafter` (math area at
  O0, `NIJI_NO_VERDICT_CACHE=1`), shiki, nextest durations: 2642 -> 1702 test-s, the heavy modules 0.57-0.80x
  (the oracle runs in niji-mathtools at O3 and in the C programs), the five sub-10 s modules +0.1-0.3 s each. Wall
  time on a shared host, used only to show no slowdown, not claimed as a gain.
* Counts (job `products-area-binaries-2-counts`, shiki, same unit-second method): see the report json and the table
  below.

Leg 2 counts (shiki, the host also ran this story's gate and plants; NOT comparable with leg 1's keke table, the
last leg does the same-host before/after on next). `counts.sh` and `units.py` (the parse of this cargo's timing
format: `mode` is now "todo" and the target is in the unit's text) are in the -2 scratch directory.

| scenario (after leg 2, 44 products test binaries) | products units | unit-s | wall |
|---|---|---|---|
| cold | 45 | 608.1 (math area 23.4, text area 30.3) | 466.8 s |
| one text file touched (getopt) | 1 | 3.6 / 3.5 | 5.5 / 4.8 s |
| one math file touched (elem) | 1 | 5.8 | 8.2 s |
| `support/oracle.rs` touched | 32 | 57.7 (math 8.6, text 6.7) | 11.1 s |
| `crates/core/src/lib.rs` touched | 44 | 63.6 | 51.2 s |

Slower: a one-file math edit rebuilds the 2.7k-line area (5.8 unit-s, 8.2 s wall); before, one ~200-line target.
Faster: the 12 math targets were 12 units of every helper and library change, now one.

Leg 2 jobs (shiki): gate `products-area-binaries-2-gate` rc 0 (direct tier; FULL: the train's for .config/nextest.toml,
crates/products/Cargo.toml, xtask), plants `products-area-binaries-2-plants-2` 7/7 caught (`-plants` was refused at
its pattern check: superseded), counts `products-area-binaries-2-counts`, `-mathbefore`, `-mathafter` rc 0.

Leg 2 close-out: `products-area-binaries-2-test` (`cargo nextest run -p niji-products -p xtask`, head ad79e4939) rc 0,
916 passed, 1 skipped. Precheck GREEN.

## Leg 3 (done, PRODUCTS-AREA-BINARIES-2): the `system` area, 14 modules, ~3.1k lines

admin, catalogs, dns, fstree, mntent, netdb, noproc, nscache, patterns, posixipc, process, syslog, terminals, users
(`_products`, from niji): exactly nextest's `privileged` group. aio_products stays a niji target (it runs beside
the group, not in it, AIO-ONE-REFERENCE; one area holding it would need a `& !test(..)` group filter): it moves with
the runtime area.

* The group filter is the whole binary, `binary_id(niji-products::system)`; the priority filter
  `binary_id(niji-products::system) | binary(=aio_products)`. `affected::test_group_binaries` accepts a
  `binary_id(<package>::<binary>)` term (kept as `<package>::<binary>`; any other form still gives None) and
  `in_test_group` matches a target by its binary or its `<package>::<binary>` (a module: its area).
* noproc: `scratch::base()` (its own `mod scratch`), not `crate::scratch`.
* Doc and record paths (D-7.23, D-13.17/18, D-16.14/16, D-31.28, D-X.12, D-X.218, spec/behaviour/noproc.md,
  spec/tools/regex_posix_reference.py, boundary test comments, docs/nextest.md) point at `crates/products/tests/system/`.
  Generated views (codemap, plan/07-decisions) are the train's.
* 3.1k lines is 1.25x the ~2.5k guidance; splitting it in two would add a binary and a second group term for ~1 s
  less per one-file edit. Counts below.

Leg 3 counts (job `products-area-binaries-2-counts-3`, shiki, `counts3.sh` in the -2 scratch directory: leg 2's
scenarios and `units.py` parse, a fresh target, plus a one-file system edit; the host ran this story's gate and other
work at the time, so NOT comparable with leg 2's table; the last leg does the same-host before/after on next):

| scenario (after leg 3, 31 products test binaries) | products units | unit-s | wall |
|---|---|---|---|
| cold | 32 | 189.2 (math 14.2, text 10.2, system 8.9) | 230.6 s |
| one text file touched (getopt) | 1 | 0.9 / 1.4 | 1.6 / 2.0 s |
| one math file touched (elem) | 1 | 1.8 | 2.6 s |
| one system file touched (users) | 1 | 1.1 | 1.7 s |
| `support/oracle.rs` touched | 19 | 19.4 (math 3.0, text 2.5, system 1.4) | 4.4 s |
| `crates/core/src/lib.rs` touched | 31 | 29.5 | 31.3 s |

Leg 3 jobs (shiki, head 7dd535628): gate `products-area-binaries-2-gate-3` rc 0 (direct tier; all 14 system modules ran, 101 products tests passed, 3080 in all; FULL: the train's for .config/nextest.toml, crates/products/Cargo.toml, xtask), test job `products-area-binaries-2-test-3` (`cargo nextest run -p niji-products -p xtask`, the escalation's changed crates' tests), plants
`products-area-binaries-2-plants-3` 12/12 caught (leg 2's 7 again on this head plus leg 3's 5), counts
`products-area-binaries-2-counts-3` rc 0, precheck GREEN. Selection (`affected --list --files`): a system module selects
itself only, `system/main.rs` all 14 modules, `support/timeout.rs` the modules that include it (system and text seen) and the niji targets that do.

`products-area-binaries-2-test-3` rc 0 (head 067ac7440, 933 passed, 1 skipped).

## Merge with next (done, PRODUCTS-AREA-BINARIES-2 leg-3 refresh, ruling #10350)

`git merge origin/next` (next af9a58a2f) as merge commit 7bff1b6d7; the branch merges cleanly with next again.

* `xtask/src/affected.rs` (`docs_read_by_code_select_their_readers`): next's XTASK-DOC-READERS comment plus this
  branch's `has(&s, crate::products_area::PACKAGE, "patterns_products")`.
* `crates/core/tests/support/skip_note.rs`: next's `bounded`/`bounded_line`/`ratchet`/`ratchet_line`
  (HOT-TEXT-COUNTS-ON-PASS) kept beside this branch's `test_set`/`SET`; `note()` prints `<kind> <test set>: ...`
  (the products module in an area, else the crate), so an area never prints `COUNT text:`. The readers
  (`cargo xtask nextest`'s `skip_report`/`near_edge`, affected's `count_skips`) key on the `COUNT `/`SKIPPED ` prefix
  and the `: ` separators only; a module name keeps them. Their doc comments now say `<test set>`.
* `skip_note_visible` (extended, no new file) includes a second copy as `mod probe_products` (with
  `clippy::duplicate_mod` allowed, as the area roots do) and checks its SKIPPED and COUNT lines name `probe_products`.
* Found by the merged head's gate (`products-area-binaries-2-gate-4`, red): `nscache_reach`'s
  `the_one_mode_tests_are_the_known_programs` listed `crates/core/tests/*_products.rs` only, so since leg 3 it saw aio
  and mallocdbg alone (catalogs, fstree, mntent, posixipc, syslog live in `crates/products/tests/system/`). It now
  reads `crates/core/tests` and every area directory. Gate-3 did not select nscache_reach for the leg 3 move (a
  test that lists a directory is not selected when files leave it); the merge's skip_note change selected it. Leg 4/5
  moves: grep the tests for `read_dir` over `crates/core/tests` before each move.
* Plants: 14 (leg 2's 7, leg 3's 5, note-names-binary, nscache-areas-off), all on the final head.

Jobs (shiki): precheck GREEN on 7bff1b6d7; `products-area-binaries-2-gate-4` rc 1 (8b93ca177: the nscache_reach
failure above and clippy duplicate_mod; superseded), `products-area-binaries-2-plants-4` refused (directory existed;
superseded), `products-area-binaries-2-plants-5` 13/13 caught (8b93ca177; superseded by -6), then on 220d3c2b8:
`products-area-binaries-2-gate-5` and `products-area-binaries-2-plants-6` (results in the report json).

Same-host before/after counts on next were not run this leg (no host time left before the run's deadline):
`counts4.sh` and `units4.py` in the -2 scratch directory (copied to shiki `~/work/PRODUCTS-AREA-BINARIES-2/`) run
`before` (a copy of next) then `after` (this branch) with leg 3's scenarios on one idle role:
`counts4.sh <next tree> ~/w/<role>`. Use them for the last leg's net table (ruling #10310).

## Leg 4 (done, PRODUCTS-AREA-BINARIES-3, branch `task/products-area-binaries-3`): the `image` area, 6 modules, ~3.9k lines

cold_bss, heap_meta, hot_text, iconv_reloc, mallocdbg, tool_symtab (`_products`, from niji). No merge was needed:
`git merge-tree` against next c9e8c8171 (12 commits past the leg 3 merge) was clean and touched none of these files.

* `affected::LAYOUT_TESTS` (hot_text, heap_meta, cold_bss) and `nextest::PASS2_PRODUCTS` (heap_meta, hot_text;
  timers stays `("niji", ..)` until leg 5) name `(crate::products_area::PACKAGE, <module>)`. The second pass's
  kept terms are `(binary_id(niji-products::image) & test(/^<module>::/))` (`nextest_term`); every other image
  module runs in the first pass only, as before. `pass_targets` and the layout selection go through discovery's
  module targets, unchanged code.
* `plants::names_layout`: `--test image` / `--test=image` (an area holding a layout module, no module filter) is a
  layout command, so such a plant builds traced (conservative; `--test image -- iconv_reloc_products::` is traced too).
* `PASS2_PRODUCTS`' source check (`products_targets_run_in_the_second_pass_only_when_listed`) finds a module's file
  through `products_area::locate`.
* The modules include `support/*` and `data/hot_text_bounds.tsv` by path (`../../../core/tests/...`);
  `CARGO_MANIFEST_DIR/../..` is the root from crates/products too. The fault counts are the child programs' own
  (getrusage in the static programs), so the harness at opt-level 0 counts the same.
* Size: 3.9k lines (1.55x the ~2.5k guidance; hot_text alone is 2.45k). Kept as one area: splitting keeps a binary
  for a smaller edit; the same-host one-file numbers are in the table below.
* Doc, record and tool-comment paths (46 decision records, tools/hottext/*,
  xtask comments, the bounds table header) point at `crates/products/tests/image/`; generated views are the train's.
* Selection (`affected --list --files`): a module file selects itself, `image/main.rs` all 6, `hot_text_bounds.tsv`
  and `oracle/page_faults.c` and `tools/hottext/ldso_trace.sh` select `niji-products::hot_text_products`, a libc.a
  source (`crates/kernel/src/lib.rs`) the three layout modules.

Leg 4 jobs (shiki): the first set ran on 097f9a7b9 whose committed Cargo.lock lacked leg 2's niji-math /
niji-mathtools dev-dependency entries (cargo rewrote it in the role; committed as 4b3ff3856), so it was rerun on
the final head as gate-2 (16 suites, 3206 passed), test-2 (1007 passed, 1 skipped), plants-2 (19/19) and counts-2;
first set: gate
`products-area-binaries-3-gate` rc 0 (direct tier, 15 suites, 3193 passed; all 6 image modules ran, 59 tests; the
two near-edge hot_text WARNs are the ones gate-5 printed on next's code; FULL: the train's for xtask files), test job
`products-area-binaries-3-test` (`cargo nextest run -p niji-products -p xtask`) rc 0, 1007 passed, 1 skipped; plants
`products-area-binaries-3-plants` 19/19 caught (the 14 earlier legs' plants again plus 5 for this leg); counts
`products-area-binaries-3-counts` (below).

Leg 4 counts (jobs `products-area-binaries-3-counts` on 097f9a7b9's code and `-counts-2` on the final head, shiki,
`counts5.sh` + `units5.py`: the same host and role, one tree after the other, no other job of this story running,
but the host at load average ~17 on 12 CPUs from other roles, so wall times are noisy; before = next c9e8c8171 (no
products package, 73 targets at opt-level 2), after = this branch (text, math, system, image areas at opt-level 0,
21 targets left); products test units from cargo `--timings`, `cargo test --no-run -p niji -p niji-math -p
niji-boundary [-p niji-products]`; "run 1 / run 2"):

| scenario | before: units, unit-s, wall | after: units, unit-s, wall |
|---|---|---|
| cold | 73, 419.1 / 352.3, 204.4 / 218.3 s | 27, 110.8 / 110.7, 183.8 / 166.6 s |
| one text file (getopt) | 1, 0.2 / 0.3, 0.8 / 0.8 s | 1, 0.9 / 0.9, 1.4 / 1.4 s |
| one math file (elem) | 1, 0.2 / 0.2, 0.8 / 0.8 s | 1, 1.3 / 1.3, 1.8 / 1.8 s |
| one system file (users) | 1, 0.2 / 0.2, 0.8 / 0.8 s | 1, 1.0 / 0.9, 1.5 / 1.4 s |
| one image file (hot_text, 2.45k lines) | 1, 0.5 / 0.5, 1.0 / 1.0 s | 1, 0.8 / 0.7, 1.4 / 1.2 s |
| one image file (cold_bss) | 1, 0.1 / 0.1, 0.7 / 0.6 s | 1, 0.7 / 0.7, 1.2 / 1.2 s |
| `support/oracle.rs` touched | 62, 23.8 / 23.1, 3.4 / 3.3 s | 19, 9.9 / 16.4, 2.6 / 3.2 s |
| `crates/core/src/lib.rs` touched | 73, 26.7 / 41.5, 22.4 / 23.4 s | 26, 12.3 / 22.3, 18.3 / 24.4 s |
| products test binaries | 73 | 26 (25 + the package's empty lib's unit-test binary, counted as legs 1-3 did) |

Reproducible: a one-file products edit +0.4 to +1.0 s wall; products unit-s of a helper or library edit about halve,
of a cold build -70% (-20 to -50 s wall). Not shown at this load: a wall gain for a library edit (-4.1 s, then +1.0 s;
the library's own crates dominate that build). The carried premise figures (library ~335 -> ~20 unit-s, one-file
1.9 -> 3.3 s, from a loaded keke) do not hold on current next on this host. The warm gate wall time (leg 5's step)
decides the net; flagged to the coordinator (ops flag, info).

## CI release step (done, PRODUCTS-AREA-BINARIES-4, branch `task/products-area-binaries-4`)

-3 went CI RED in the release step: ci_gate_cmd runs `cargo xtask nextest -p niji --test hot_text_products`, and
cargo found no such target after leg 4 (mei log: `cargo test --no-run ... --package niji --test hot_text_products`
exited 101). `cargo xtask nextest` now resolves each `--test <module>` through `products_area::resolve_test_args`:
`--test <area>` plus `-E (binary_id(niji-products::<area>) & test(/^<module>::/))`, ANDed with the caller's `-E`;
non-module `--test`s stay whole (`binary(=t)`); no module named: the arguments pass through unchanged; `-p <other>`
beside a module: an error naming the area. On a tree before the move, cargo finds `--test hot_text_products` by name
across the workspace with no `-p` (checked: `cargo nextest list --test timers_products` lists niji::timers_products
only; next's `xtask nextest` passes its arguments through, identical to af9a58a2f's), so one command serves both.

EXACT ci_gate_cmd change (ops window; it works on next as it is, so apply it BEFORE this branch rides a train, or the
train goes red the same way; ops/db.py seed and the live setting):

1. `NIJI_FULL_PROFILE=1 cargo xtask nextest -p niji --test hot_text_products --failure-output final`
   -> `NIJI_FULL_PROFILE=1 cargo xtask nextest --test hot_text_products --failure-output final` (drop `-p niji`).
2. The failure rewrite: after the move nextest prints `niji-products::image hot_text_products::<test>`; to keep the
   `test <name>` form (systemic signatures, #8162 start-up values) on both trees, the sed becomes
   `s/^ +[A-Z-]+ +\[[^]]*\] +(\([ 0-9/]+\) +)?[^ ]+ +([a-z0-9_]+_products::)?([^ ]+).*/FAILED: release start-up check: test \3 ... FAILED/`
   (`\2` -> `\3`, one optional group added; checked on both line forms).
3. tests/test_ci_release_step.py asserts the old `-p niji --test hot_text_products` text: update it, and add a sample
   line in the area form to `LOG`.
4. rules/developer-flow-reference.md §9 (`cargo test -p niji --test hot_text_products`) ->
   `NIJI_FULL_PROFILE=1 cargo xtask nextest --test hot_text_products`.

Jobs (shiki, head b8520c29c, all rc 0): `products-area-binaries-4-relstep` (CI's release step as CI runs it, a
sibling copy without target/, `NIJI_FULL_PROFILE=1 cargo xtask so` then the new command: resolved to `--test image -E
(binary_id(niji-products::image) & test(/^hot_text_products::/))`, 44 passed, the 15 other image tests filtered out),
`products-area-binaries-4-gate` (direct tier, 22 suites, 4892 passed, conformance 165; FULL: the train's for the
xtask files), `products-area-binaries-4-plants` (5/5 caught: resolution off, package check off, caller `-E` dropped,
`--` ignored, main.rs wiring off), `products-area-binaries-4-test` (`cargo xtask nextest -p xtask`, the changed
crate's tests the escalated gate does not run: 846 passed). Precheck GREEN. Not run: the same release run on a next tree (a cold full-profile
build on a host at load ~40); cargo's lookup of a bare `--test` name is what the `timers_products` check shows.

Leg 4's next step (done in leg 5): leg 5 (`runtime`, list below) from this head: `git fetch` and `git merge-tree` against origin/next
first. Before moving, grep the tests for `read_dir` over `crates/core/tests` (nscache_reach was the leg 3 case). Leg 5
moves `timers_products` (the last `("niji", ..)` entry of `PASS2_PRODUCTS`), `aio_products` (the nextest priority
filter `binary_id(niji-products::system) | binary(=aio_products)` in .config/nextest.toml and the system group's
neighbour) and `failinject_products` (niji-boundary, not niji). Then the final net table with `counts5.sh` (this run's
scratch, copied to shiki `~/work/PRODUCTS-AREA-BINARIES-3/`; add the runtime scenarios) and route the plants judge.

## Leg 5 (done, PRODUCTS-AREA-BINARIES-5, branch `task/products-area-binaries-5`): the `runtime` area, 21 modules, ~3.4k lines

aio, backtrace, crt, cxx_throw, deb_symbols, digits_dots, forced_unwind, gai_down, gai_queue, gmon, hostconf_diag,
hostconf_env, iconv_codespace, legacy_default, libmvec, netaddr, ns_parse, sonames, thread_db, timers (`_products`,
from niji) and failinject (from niji-boundary). Branch from next ddd83aeee (merge-tree against next d96e9e3c0: clean).
After this leg no `*_products` target is left outside niji-products. `read_dir` over crates/core/tests: only
nscache_reach, which already reads the areas.

Done (commits 24842795c, f3ba0c6a4, 6cef8a9c3, f2c3ce846, a6f3ce487):
* Move; support paths `../../../core/tests/support/`; libmvec's C source `../core/tests/c/libmvec_lanes.c`.
* `AREAS` gains `runtime`; `PASS2_PRODUCTS`' timers entry is `(PACKAGE, "timers_products")`; nextest.toml: aio's
  priority term `(binary_id(niji-products::runtime) & test(/^aio_products::/))`, iconv_codespace's shard term likewise.
* Test `products_area::the_nextest_config_names_modules_in_their_areas`: every module a test term names is in the
  area named before it on the line (the binary matches, the filter matches nothing, so nextest accepts it and the
  override silently stops applying). A stale `binary(=x)` or `binary_id(x)` needs no check: plants
  `aio-priority-stale` (plants-3) and `area-name-stale` (plants-4) showed nextest refuses the whole config on every
  run ("operator didn't match any binary names" / "binary IDs"), so the first version's two other checks were
  dropped (a6f3ce487, then the commit after it).
* affected GATE-TIER-3b (`support_c_call`): area modules have no support directory (they name C files by full path),
  so since legs 1-4 a printf change did not reach area modules with C oracles. Fixed: the caller passes niji-products
  targets, and `support_c_call` follows a support file the target names by full path (`"crates/...c"`).
* affected `support_namers` (f2c3ce846): a core oracle file only an area module names (aio_diff.c) fell back to
  every niji target naming `oracle/` (31). When a target of another crate names the file (or a file naming it) by
  path, the in-crate namers are the (possibly empty) set; the cross-crate rule selects the area module.
* Doc, record and comment paths point at crates/products/tests/runtime/; D-X.218 has a leg 5 sentence.
* The plants judge routing (open question below): dropped, the verdict is already right.

Jobs on the final code head c3168071a (shiki role sh5; later commits are handoff files only): `-gate-5` rc 0
(direct tier, 21 suites, 3968 passed, conformance 10; aio_products selected and green; the two near-edge hot_text
WARNs are next's; FULL: the train's for the xtask and nextest.toml files), `-plants-5` 5/5 caught (`plants4.txt`:
runtime-main-off, pass2-timers-niji, module-wrong-area, support-c-by-path-off, namers-elsewhere-off), `-relstep-2`
rc 0 (CI's release step as CI runs it, `relsim.sh` from leg 4: a sibling copy without target/, `NIJI_FULL_PROFILE=1
cargo xtask so`, then `cargo xtask nextest --test hot_text_products`: 45 passed, 15 other image tests filtered),
`-counts` (the net table below; measured the move commit 24842795c, later commits change xtask only).

Earlier (superseded): `-test` (stopped), `-gate` rc 1 (clippy collapsible_if, 3 affected tests, an aio diff),
`-plants` rc 2 (baseline stop), `-test-3` rc 1 (the support_namers fallback), `-gate-2`/`-plants-2` stopped (old
head), on f2c3ce846: `-test-4` rc 0 (`cargo xtask nextest -p xtask`, 891 passed), `-gate-3` rc 0 (21 suites, 3968
passed; aio_products selected and green), `-plants-3` rc 0 (5 CAUGHT, aio-priority-stale caught by nextest's config
check, which led to a6f3ce487); on a6f3ce487: `-gate-4` rc 0, `-plants-4` 6/6 (area-name-stale caught by nextest's
config check, which led to c3168071a), `-relstep` stopped (superseded by the head change).

The gate-1 aio diff (`aio_products::aio_equals_the_reference`, workers/ENOSYS configuration, `aio_suspend` with a
SIGUSR1 handler at 100 ms: libniji `-1 EAGAIN` after the full 600 ms, reference `EINTR`, host load ~50) did not
repeat in gate-3 or gate-4. The C program and libniji are unchanged by the move; reported INFORMATIONAL as a possible
libniji finding under load (signal during the worker engine's suspend), not caused by this story.

EXACT NEXT STEP: none in this series (the merge with next after the xtask split and the native filterset fix are
done, see below; the train's tests-native step is the check that remains). The ops-side ci_gate_cmd change (above) is applied (ruling #10738); the
release step resolves `--test hot_text_products` through `cargo xtask nextest` on this head as on next.

### Net of the series (job `products-area-binaries-5-counts`, shiki role sh5, `counts6.py` in shiki
`~/work/PRODUCTS-AREA-BINARIES-5/`): before = the pre-series base f05720426 (73 products targets, opt-level 2),
after = 24842795c (5 areas at opt-level 0; the later commits change xtask only). `cargo test --no-run -p niji -p
niji-math -p niji-boundary [-p niji-products]` (every package holding products tests; the rest of the workspace is
the same in both), 3 reps, before/after interleaved (order alternating), fresh target per rep, medians (min-max).
Host NOT quiet: load1 30-62 on 26 CPUs during the builds (no timing host builds; CPU seconds are the steadier column).

| scenario | before | after |
|---|---|---|
| cold | n=3 wall 416.6 s (324.8-423.4), CPU 1521.8 s (1489.6-1669.7), products units 73 / 784.9 unit-s | n=3 wall 491.6 s (294.7-497.1), CPU 1387.6 s (1257.5-1476.9), products units 7 / 108.6 unit-s |
| warm-noop | n=3 wall 1.4 s (0.6-2.4), CPU 0.8 s (0.5-0.9), products units 0 / 0 unit-s | n=3 wall 0.7 s (0.4-0.8), CPU 0.6 s (0.4-0.7), products units 0 / 0 unit-s |
| one-file-text | n=3 wall 1.3 s (0.8-2.8), CPU 0.9 s (0.9-1.1), products units 1 / 0.4 unit-s | n=3 wall 2.1 s (1.4-2.6), CPU 2.1 s (1.6-2.3), products units 1 / 1.4 unit-s |
| one-file-runtime | n=3 wall 1.4 s (0.9-2.3), CPU 1.0 s (0.9-1.1), products units 1 / 0.5 unit-s | n=3 wall 2.0 s (1.5-2.5), CPU 2.1 s (1.7-2.3), products units 1 / 1.5 unit-s |
| helper | n=3 wall 13.3 s (7.3-15.9), CPU 34.8 s (32.1-52.2), products units 62 / 96.2 unit-s | n=3 wall 4.1 s (3.7-5.0), CPU 15.3 s (12.8-15.6), products units 5 / 14.1 unit-s |
| library | n=3 wall 46.6 s (44.5-78.4), CPU 132.0 s (116.3-138.5), products units 73 / 72.7 unit-s | n=3 wall 34.3 s (24.4-39.0), CPU 104.6 s (94.3-113.2), products units 6 / 15.8 unit-s |
| target before | n=3 bytes 2815486722 (2815469204-2815492756), test binaries 272, products binaries 73 | |
| target after | n=3 bytes 2521776440 (2521738916-2521780551), test binaries 205, products binaries 6 | |

Against the projection (row by row):
* Library edit (projected ~335 -> ~20 products unit-s, "about 10x"): products unit-s 72.7 -> 15.8 (-78%), but the
  whole build's CPU 132 -> 105 s (-21%) and wall 46.6 -> 34.3 s (-26%): the library's own crates dominate the build,
  so the projection's unit-second ratio overstated the wall gain about 4x.
* Helper edit (`support/oracle.rs`): 62 -> 5 products units, CPU 34.8 -> 15.3 s, wall 13.3 -> 4.1 s: the clearest gain.
* Cold full build: CPU 1522 -> 1388 s (-9%); wall 417 -> 492 s median but the spread (295-497 after, 325-423 before)
  is larger than the difference at this load: no wall claim either way. Products unit-s 785 -> 109.
* One-file products edit (projected 1.9 -> 3.3 s): wall +0.6 to +0.8 s (1.3 -> 2.1 text, 1.4 -> 2.0 runtime), CPU
  +1.1 s: the cost of rebuilding a ~3k-line area at opt-level 0 instead of one ~200-line target, as projected in sign,
  smaller than projected.
* Target bytes -294 MB (2.82 -> 2.52 GB, -10%); test binaries 272 -> 205 (products 73 -> 6: 5 areas + the
  package's empty lib unit-test binary).
* Not measured: the warm gate wall time (a gate on a loaded shared host is not comparable run to run).

## Merge with next after the xtask split (done, PRODUCTS-AREA-BINARIES-6, branch `task/products-area-binaries-6`)

CI's merge into next stopped on xtask/src/affected.rs: the xtask split moved that file into `xtask/src/affected/`.
Merged origin/next (b0d9b23bc) and took next's layout. Leg 5's edits now live here:

* `has_support` (area modules have no support directory of their own): `affected/select.rs`;
* `support_namers`' `elsewhere` rule and `support_c_call`'s by-path oracle files: `affected/reach.rs`;
* the runtime-area expectations (aio, crt, timers as `niji-products` modules; the `FAILED:` id of an area test):
  `affected/tests.rs`.

No other file conflicted. next's edits to `image/hot_text_products.rs` and `image/heap_meta_products.rs` merged as
they were. The stale old-path mentions left in the tree (docs/differences-from-glibc.md, plan/07-decisions/*.md:
generated views; plan/reviews/*: dated reviews) are the same set the branch had before the merge.

Jobs (mei role s1, synced with `--base origin/next`, head 9b5acc450; later commits are handoff files only):
`products-area-binaries-6-gate` rc 0 (direct tier, 21 suites, 4003 passed, conformance 10; the xtask unit tests
included; FULL: the train's for the xtask and nextest.toml files), `-plants` 6/6 CAUGHT (handoff/PRODUCTS-AREA-
BINARIES-6-plants.txt: leg 5's five at their new files, plus has-support-area-off), `-relstep` rc 0 (relsim.sh:
`cargo xtask nextest --test hot_text_products` resolved to the image area, 45 passed).
`-test` rc 1 ran beside the gate before `target/niji` existed (deb_loader_prefix and the so manifest test need
`cargo xtask so`; plus the clock test below). `-test-2`, run after the gate had built the products: 917 of 918.
The one failure is `plants::clock::tests::a_run_of_many_processes_is_charged_its_cpu_share_under_load` ("not judged
... rerun on a quieter host", mei load 40-70). That is next's code; next fixed it in 399e44c50
(task/clock-test-under-load), which landed after this merge. The gate's run of the same test passed.

Counts were not re-measured. The net table below measures the move commit 24842795c against the pre-series base.
This leg changes only xtask, which the measured `cargo test --no-run` builds do not compile. Measuring the merged head
again would mix next's own changes into the "after" side.

## Native filterset names binaries only (done, PRODUCTS-AREA-BINARIES-7, branch `task/products-area-binaries-7`)

CI red on 961deb668 (train 1255): the tests-native step stopped before any test. nextest refused the second
pass's filterset: `binary_id(/_products$/)` matched no binary once leg 5 moved the last `*_products` targets.
The story gate does not run that step (`cargo xtask test-pass2` / `cargo xtask test` do), so only CI saw it.

* `nextest::products_once_term` names the area binaries from `products_area::AREAS`
  (`binary_id(niji-products::<area>)`), no pattern and no `package(..)`.
* `nextest::products_once` is now "a module of an area binary not in PASS2_PRODUCTS" (was: any name ending
  `_products`). A `*_products` target outside the package runs in both passes, in affected too (it agrees with the
  filter). affected/tests.rs expectations follow.
* `nextest::tests::filter_terms_name_binaries`: every `binary_id`/`package` term of `pass1_filter`, the later-shard
  filters must name a package or test binary of the workspace read from the tree (`tests/<t>.rs`,
  `tests/<t>/main.rs`); a pattern is refused. `.config/nextest.toml` is not scanned: nextest refuses such a term
  there on every run, the gate included (a plant showed it). D-X.218 records the rule and the test.
* Plants: handoff/PRODUCTS-AREA-BINARIES-7-plants.txt (the pattern back, a removed PASS0_ONLY binary,
  products_once by suffix).

Jobs and their heads: the report json (`handoff/reports/PRODUCTS-AREA-BINARIES-7.json`).

## Open questions

* Resolved (#10310): keep ~2.5k-line areas; report the full net table at the last leg.
* `test_uses_products(krate, "text")` (plants' judge of `cargo test -p niji-products --test text`) finds no target
  by an area name, so it answers "may use products" (conservative: the plants tool rebuilds the products). Route it
  through `products_area` in leg 2 (`modules_of(area)`, any module `products`). Leg 4 note: the verdict is already
  right (every products module uses the products); routing only restores `reach::selected_tests_read`'s per-test
  narrowing for a plant filtered to tests of a products module that read none, which is rare. Leg 5:
  dropped (no plant of the series needed the narrowing; the conservative verdict costs a products rebuild only).

## Next legs (one area each; keep next green at every push)

2. `math`: done (leg 2 above).
3. `system`: done (leg 3 above); aio_products goes to `runtime`.
4. `image`: done (leg 4 above).
5. `runtime` (aio, crt, cxx_throw, forced_unwind, backtrace, gmon, thread_db, libmvec, sonames, deb_symbols,
   legacy_default, timers, gai_*, hostconf_*, digits_dots, netaddr, ns_parse, iconv_codespace, failinject) and the
   final before/after table: done (leg 5 above, the net table below); the plants judge routing dropped.

## Do not redo

PRODUCTS-ONE-BINARY's before table and area-size table. The counts script is `counts.sh` in the scratch directory
(copied to keke `~/w/r5-counts.sh`); its unit-second parse is the one-liner over `cargo-timings/*.html` recorded in
the report.
