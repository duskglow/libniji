# SO-MUTANT-PRODUCTS: rebuild only the products a plant's command reads (handoff, leg 1)

Branch `task/so-mutant-products` (from origin/next 611a2680a). Role mei s2. Leg 1 ended at a clean boundary
(context near its limit) with the code written but NOT YET COMPILED: the mei slot queue stalled (18 of 36 cores
running, 3 N jobs waiting over an hour, flagged #10079), so no job of this story has run yet.

## Step 0 (measurement): sample and reads, times pending

Sample plants file (moved sites re-pointed in the same files): `handoff/SO-MUTANT-PRODUCTS-sample-plants.txt`,
(the role's copy is in the story's work directory). Job `so-mutant-products-before` (plants tool on unchanged
origin/next, `--dir /mnt/zram/claude/SO-MUTANT-PRODUCTS/plants-before-1`) was QUEUED at 05:05:45Z and had not started
at 06:05Z. Do NOT sync the role until that job has printed its first `plants:` lines (it compiles xtask and copies the
source at its start; a sync before that would measure the new code as "before").

| plant (12-08..10 source) | file | command | products its tests read (from the sources) | narrowed set |
|---|---|---|---|---|
| head-nan-open (SCANF-INPUT-WINDOW-3) | crates/core/src/num/parse.rs | `cargo test -p niji --test s08_numeric_clauses` | libc.a (nm); `-lm` is the host's | libc,libm (the text rule sees `-lm`) |
| tls-filesz-over (GO-TLS-EMPTY-IMAGE, site moved) | crates/ld/src/tls.rs | `cargo test -p niji-ld --test tls --test dlopen` | ld.so, libc.so.6, niji-crt1.o, libc.a | libc,ld |
| holder-extent (LOADER-OBJECT-RECORD) | crates/boundary/src/ld/dlopen/dlsym.rs | `cargo test -p niji-ld --test runpath_search` | ld.so, libc.so.6, niji-crt1.o | libc,ld |
| sc-null-s (STRCPY-MEMCMP-SHORT-CLASSES plants-3) | csys/src/machine/scan.S | `cargo test -p niji-boundary -- strcpy` (all targets) | unsure | full |
| fixed-slot (LS-HEAP-FOOTPRINT-2, traced) | crates/rt/src/heap.rs | `cargo xtask so && cargo test ... heap_meta_products` | everything (runs `so`) | full |

Every product crate (libc-so, libm-so, libresolv-so, ld-so, ldconfig-bin, localedef-bin) depends on niji-boundary,
which depends on every library crate: a mutant in crates/ is an input of every Rust product, so the saving comes only
from what the command reads. Unread by 3 of the 5: placeholders + libresolv, libm/libmvec (2 of 5), ldconfig,
localedef, utilities, the layout check. Premise numbers (mei, one boundary mutant, 205 s wall): libresolv 25, libm 80,
utilities 8, layout 17 on the critical path, plus early-cargo-ldconfig/localedef beside it. Decision rule (25% of the
median rebuild on products no command reads) still to be computed from the before job's `.so.log` step lines
(`grep step: <dir>/logs*/<id>.so.log`).

## What the code does (uncompiled)

- `cargo xtask so --products libc,ld` (groups libc, ld, libs, libm, tools; xtask/src/so.rs `Products`, `GROUPS`,
  `run_so_only`, `partial_refused`): builds only those groups over a finished full set of the same tag, profile,
  ungrouped layout and toolchain (else a full build, with the reason printed); clears nothing; no import, no cache;
  skips the layout check; writes `target/niji/.products-baseline` (files whose identity did not change) and a manifest
  whose profile line is `<profile> <layout> partial <set>`. The libc chain is wrapped in a closure (`libc_chain`).
- plants (xtask/src/plants.rs): `Config::narrow` = `plants_narrow` (cargo tests of named `--test` targets only; text
  rule `affected::products_named`), used for the mutant rebuild when the copy holds the unmutated ungrouped baseline;
  the command runs under `so_cache::Reads::start_on` (watcher on target/niji); a read of a listed file or no watcher
  reruns on a full rebuild (`<id>.so-full.log`) and says so in the plant's line.
- Tests: `a_partial_rebuild_whose_command_reads_a_left_product_runs_again_on_a_full_one`,
  `a_plant_is_narrowed_to_the_groups_its_test_targets_name` (plants.rs). Docs: docs/plants.md paragraph,
  CONTRIBUTING.md command line, D-X.214 (reserved).

## Exact next step

1. Wait for `so-mutant-products-before` to start (its job log's first `plants:` line),
   then sync and compile: `cargo xtask clippy` / `cargo test -p xtask --bin xtask plants::tests::a_p` on the role
   (jobrun kind test). Expect compile fixes (closure borrows in `run_so_only`, `Layout` path in plants.rs).
2. Finish step 0 from the before job; if the rule fails, record in docs/saturation and stop (DO NOT LAND).
3. Plants file for the new code (the stale check `stale.is_empty()`, `narrow_one`'s `t.unit` check, `want(Group::Ld)`),
   gate (`cargo xtask affected --run`), after job = same sample file on the new head; before/after table here.
