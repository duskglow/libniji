# PLANTS-REBUILD-ONLY-NEEDED: handoff (final, shift 3)

Branch `task/plants-rebuild-only-needed`, base `origin/next` c356487b9; code final at 9ed00bce1, record 8ac981983, head =
this note's commit. so.rs and main.rs untouched (no claim needed). Decision record D-X.190.

## What changed

- `xtask/src/plants/reach.rs` (new): lexer + module walk; `selected_tests_read` judges a products test target by
  the tests the command's filters select (walk from each selected `#[test]` fn through the module-level fns the
  reached code names, plus item text). Unsure cases keep today's whole-target verdict (full build), printed per plant.
- `xtask/src/plants.rs`: `judge_plants` judges each plant on the tree and on the tree with its mutant (either "uses"
  wins); `transcripts_read_none`: `cargo xtask transcript check <ldconfig transcripts>` reads no products.
- Fixed on the way: the gate's products-unit-test text scan misread my strings/fixture (f721a7b36, 7b0f50c8d); the
  transcript fixture never parsed (14f65c145); flake `a_busy_warm_copy_gives_a_cold_copy`, 30/160 runs before, 0/160
  after (14f65c145, team post #6).
- docs/plants.md "Narrowed to the selected tests"; records/decisions/D-X/D-X.190.toml.

## Step 1: survey (30 last landed plants files; n/r/m = plants / read products / rebuilt with mutant)

| story | host | wall s | n/r/m | baseline so s | per-mutant so s | mutated paths | commands |
|---|---|---|---|---|---|---|---|
| LDCONFIG-QUIET | mei | 668 | 10/2/2 | 295+309 | 333+349 | crates/ld | cargo test ldconfig; xtask transcript check (ldconfig) |
| DSC-SOURCE-VERSION | mei | 923 | 5/5/5 | 414 | 5x~60 | tools/deb | cargo test deb_manifest <filter> |
| DSC-BINNMU | mei | 760 | 10/10/10 | 339+339 | 10x~54 | tools/deb | deb_manifest, deb_version_order <filter> |
| DSC-LAYOUT-FOREIGN-COMPILER | mei | 1073 | 5/5/5 | 58+171 | 4x65+176 | xtask/src, layout/ | xtask layout tests, NIJI_FULL_PROFILE so |
| WEBSITE-LIBNIJI-ORG | mei | 228 | 16/2/2 | 78+79 | 68+69 | xtask/src/affected.rs | xtask unit tests |
| SYSINFO-NULL-EFAULT | keke | 2125 | 3/3/3 | 606 | 3x~420 | crates/boundary | s24_system_clauses s24_6_c_2 |
| MQ-OPEN-CLOEXEC-ROW | mei | 553 | 2/2/2 | 54 | 2x202 | crates/core | posixipc_products |
| RELEASE-SNAPSHOT-1201C/B/A, 1130A | mei/keke | 169-549 | 2-5 all | 54-94 | 54-100 each | tools/snapshot | test_validate.py |
| SECCOMP-ACCEPT-NR | keke | 2479 | 4/4/4 | 303 | 4x~430 | crates/boundary | affected --only conformance |
| COMPAT-OLD-VERSIONS-2-2-5 | mei | 2074 | 6/4/3 | 674+709 | 406+406+332 | boundary, spec/abi | crt_products, compat-gen |
| MALLOC-SECCOMP-SSHD-3/4 | mei | 785-1288 | 5-6 | 223-416 | 256-330 | crates/boundary | heap_meta_products (layout) |
| NIJI-SOURCE-PACKAGE | mei | 1221 | 13/13/13 | 416+437 | 12x~60+253 | tools/deb, xtask/src | deb_manifest, deb_stage_release |
| RELEASE-SNAPSHOT-1129B, SNAPSHOT-VALIDATE-SCRIPT | shiki | 572-671 | 11-12 all | 82-84 x2 | 75-106 each | tools/snapshot | test_validate.py |
| RELEASE-SNAPSHOT-1129A/1128B | shiki/mei | 1305/1604 | 6/6/6 | 449-789 x2 | 6x60-140 | tools/deb | tools/deb/build.sh --products |
| HEADERS-STAGE2-GAPS-P/Q/O | shiki/mei | 172-594 | 4-12 | 53-191 | 53-107 each | headers/, spec/abi | headers-gen && header_check |
| DLSYM-LONG-NAMES | keke | 2433 | 6/6/6 | 552+554 | 6x400-560 | crates/boundary | cargo xtask so && cargo test dlsym |
| 7 others | | 63-2204 | r=0 | - | - | | already build nothing |

## Step 3: before/after (mei, one jobrun `plants` job, 6 CPUs, serial; before c356487b9, after 9ed00bce1)

| file | plants | read before -> after | prime s | warm s | cold s |
|---|---|---|---|---|---|
| LDCONFIG-QUIET | 10 | 2 -> 0 | 566 -> 136 | 376 -> 21 | 509 -> 91 |
| DSC-BINNMU | 10 | 10 -> 7 | 592 -> 579 | 554 -> 512 | 699 -> 657 |
| SYSINFO-NULL-EFAULT | 3 | 3 -> 0 | 564 -> 20 | 562 -> 18 | 803 -> 49 |
| LD-SYMBOL-VALIDATE-ONCE | 3 | 3 -> 0 | 683 -> 7 | 684 -> 7 | 756 -> 10 |
| total | 26 | 18 -> 7 | | 2176 -> 558 | 2767 -> 807 |

All 26 plants: same verdict and same catching test in all 6 runs of their file (job log, `verdicts.py` in scratch).

## Jobs (all mei) on the final code

gate4 green (758 passed), plants3 11/11 CAUGHT (0 of 11 read products, 228 s; plants-1 on an older head: 11 of 11,
661 s), measure (above), precheck5 GREEN on 8ac981983. Superseded: gate (red, fixed), gate2, gate3, plants, plants2.

## Open / next

- next: lever P (reuse the build for mutants of `tools/snapshot`, `tools/deb` files no product build reads; 53-100 s
  per plant, RELEASE-SNAPSHOT and DSC files); a per-product build for tests reading one product (not measured).
- DSC-BINNMU's 3 narrowed plants still share the copies that build for the other 7: little wall gain there.
