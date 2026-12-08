# PLANTS-REBUILD-ONLY-NEEDED: handoff (shift 1)

Branch `task/plants-rebuild-only-needed`, base `origin/next` c356487b9. Shift 1 measured and designed; no code yet.
Role build tree: mei `~/w/s3`. No jobs started. No claim posted yet (post one before editing `xtask/src/so.rs` or
`xtask/src/main.rs`; the design below needs neither: it changes `xtask/src/plants.rs` and two small visibility/accessor
edits in `xtask/src/affected.rs`).

## Step 1: measured (decision rule first)

Rule stated before measuring: change what plants builds only where the plants jobs of the last 30 landed plants files
spent product-build time that the planted commands do not need; take the lever(s) that remove the most such seconds
with a rule that is reliable (else today's full build, said so).

Data: every build host's `~/logs/jobs.tsv` + plants logs since 11-26 (script `plantsjobs.py` in the run's scratch,
output `jobs.tsv`/`jobs30.txt` there). `n/r/m` = plants / read products / rebuilt with mutant; seconds are product
builds (two copies run in parallel, so they add to job time, not all to wall).

| story (last green plants job) | host | wall s | n/r/m | baseline so s | per-mutant so s | mutated paths | commands |
|---|---|---|---|---|---|---|---|
| LDCONFIG-QUIET | mei | 668 | 10/2/2 | 295+309 | 333+349 | crates/ld | cargo test ldconfig; **xtask transcript check (ldconfig)** |
| DSC-SOURCE-VERSION | mei | 923 | 5/5/5 | 414 | 5x~60 | tools/deb | cargo test deb_manifest <filter> |
| DSC-BINNMU | mei | 760 | 10/10/10 | 339+339 | 10x~54 | tools/deb | deb_manifest, deb_version_order <filter> |
| DSC-LAYOUT-FOREIGN-COMPILER | mei | 1073 | 5/5/5 | 58+171 | 4x65+176 | xtask/src, layout/ | xtask layout tests, `NIJI_FULL_PROFILE=1 cargo xtask so` |
| WEBSITE-LIBNIJI-ORG | mei | 228 | 16/2/2 | 78+79 | 68+69 | xtask/src/affected.rs | xtask unit tests |
| SYSINFO-NULL-EFAULT | keke | 2125 | 3/3/3 | 606 | 3x~420 | crates/boundary | s24_system_clauses s24_6_c_2 |
| MQ-OPEN-CLOEXEC-ROW | mei | 553 | 2/2/2 | 54 | 2x202 | crates/core | posixipc_products |
| RELEASE-SNAPSHOT-1201C/B/A, 1130A | mei/keke | 169-549 | 2-5 all | 54-94 | 54-100 each | tools/snapshot | python3 tools/snapshot/test_validate.py |
| SECCOMP-ACCEPT-NR | keke | 2479 | 4/4/4 | 303 | 4x~430 | crates/boundary, legacy | affected --only conformance |
| COMPAT-OLD-VERSIONS-2-2-5 | mei | 2074 | 6/4/3 | 674+709 | 406+406+332 | boundary, spec/abi | crt_products, compat-gen |
| MALLOC-SECCOMP-SSHD-3/4 | mei | 785-1288 | 5-6 | 223-416 | 256-330 | crates/boundary | heap_meta_products (layout) |
| NIJI-SOURCE-PACKAGE | mei | 1221 | 13/13/13 | 416+437 | 12x~60+253 | tools/deb, xtask/src | deb_manifest <filter>, deb_stage_release |
| RELEASE-SNAPSHOT-1129B, SNAPSHOT-VALIDATE-SCRIPT | shiki | 572-671 | 11-12 all | 82-84 x2 | 11-12x75-106 | tools/snapshot | test_validate.py |
| RELEASE-SNAPSHOT-1129A/1128B | shiki/mei | 1305/1604 | 6/6/6 | 449-789 x2 | 6x60-140 | tools/deb | `sh tools/deb/build.sh --products <outside the copy>` |
| HEADERS-STAGE2-GAPS-P/Q/O | shiki/mei | 172-594 | 4-12 | 53-191 | 53-107 each | headers/, spec/abi | headers-gen && header_check (some read) |
| DLSYM-LONG-NAMES | keke | 2433 | 6/6/6 | 552+554 | 6x400-560 | crates/boundary | `cargo xtask so && cargo test dlsym` |
| 7 others (website-asset, rustc-builtins, gaps-T/S/R, header-check-parallel) | | 63-2204 | r=0 | - | - | | already build nothing |

Findings:
- A warm products build that changes nothing still costs 53-100 s (mei/shiki): the floor of every "rebuilt with the
  mutant" line for tools/, website/ and deb mutants. A crate mutant costs 190 s (crates/ld) to 560 s (boundary, keke).
- **LDCONFIG-QUIET's 2 product plants read no products**: `cargo xtask transcript check` runs `ldconfig` as the xtask
  binary itself (`xtask/src/transcript/mod.rs` `niji_default`: `"ldconfig" => current_exe()`), and `cargo xtask`
  rebuilds xtask (it links niji_ld) with the mutant. So the whole 6.8 min replay needs no products build at all.
- **#215 (LD-SYMBOL-VALIDATE-ONCE, `cargo test -p niji-ld --test reloc reloc_quick`)**: the `reloc_quick_*` tests use
  an in-process model and the system cc; only other tests of `reloc.rs` (helper `product()`, line ~51) read `ld.so`.
  Today's rule judges the whole target ("its text names target/niji") so every plant rebuilt everything.
- Same shape: `deb_manifest binnmu_control` (the `products()` helper is reached only from some tests), likely
  `s24_system_clauses s24_6_c_2`.
- tools/snapshot and tools/deb (but `tools/deb/manifest.tsv`, read by `cetnote::check_release`) mutants never change
  the products (no non-test, non-comment reference in xtask/src, crates/*/build.rs, csys, tools/hottext), yet each
  rebuilds (lever P below). Not done in shift 1; a candidate with a guard test, or `next:`.

## Design (shift 1's decision; implement in shift 2)

Both levers narrow `plants_use_products` / `plants_read_products` (plants.rs); anything unsure stays today's rule.

1. **Transcript checks.** `cargo xtask transcript check <file>...` (mode `check`, file operands only, each an
   existing `*.transcript`): reads no products when every file's `command:` is `ldconfig` and its text does not
   `names_products`; anything else (a directory operand, another command, an option such as `--niji`/`--reference`
   at `transcript/mod.rs` ~l.192, `record`) is "may use" as today. Add to `simple_uses` beside `RUNS_NO_PRODUCTS`.
2. **Selected tests of an integration target.** For `cargo test [-p P] --test T <filters> [-- --exact]` whose target
   T is judged to use the products by its whole text: read T's file (`<crate dir>/tests/T.rs`; a directory target is
   unsure) and every module it declares (`#[path = "..."] mod x;` relative to the declaring file, else `x.rs` /
   `x/mod.rs`; one not found: unsure), recursively. Lex each (comments blanked, string/char/raw literals kept but their
   braces ignored, lifetimes vs chars). Collect module-level free fns (brace stack of `mod` blocks only) with their
   body text, and the tests (`#[test]` directly on such a fn). Roots = the selected tests (`affected::filter_may_select`
   over every `mod` name in the files, as `product_unit_tests_at` does) plus all text outside free fn bodies (consts,
   statics, impls, macros). Closure: add every free fn whose name occurs as an identifier in reached text. Reads
   products iff reached text `names_products`. Unsure (= reads, today's rule) when: no test selected; a `#[test]` not
   on a module-level free fn (macro-generated, in impls); another test attribute (`tokio::test`, `rstest`, ...);
   `include!`; unbalanced lexing; any non-`.rs` file of a support directory the target names (C oracles) names products.
   Needs from affected.rs: `pub(crate)` on `filter_may_select`, and an accessor for the crate dir of a package
   (`Repo` keeps `crates` private) and the target's support dirs (`Target.support`).
3. A plant whose command then reads nothing gets `build: none` as today (no baseline build in its copy).

Measure after (step 3): LDCONFIG-QUIET at 87b02b5ea's file (expect ~1 min warm vs 6.8), plus DSC-BINNMU (deb filters),
LD-SYMBOL-VALIDATE-ONCE (#215 reloc_quick) and one crate file (SYSINFO-NULL-EFAULT, s24_6_c_2) - before/after, warm and
cold, mei, same slot; every verdict must match.

## Next step (exact)

Implement 1 and 2 in `xtask/src/plants.rs` with unit tests in its `mod tests` (extend `which_commands_use_the_products`;
a test per unsure trigger), sync to mei s3, precheck, gate (`cargo xtask affected --run`), plants file on the new code
(plants that break the closure, the unsure triggers and the transcript rule), then the before/after table, docs
(`docs/plants.md` "Which commands rebuild the products"), D-row, report.
