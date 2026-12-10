# SO-MUTANT-PRODUCTS: rebuild only the products a plant's command reads (handoff, leg 2)

Branch `task/so-mutant-products` (from origin/next 611a2680a), head 3ac2d77f0 (code; this note on top). Role mei s2.

## Step 0 (measurement, job so-mutant-products-before, unchanged origin/next 611a2680a)

Sample: `handoff/SO-MUTANT-PRODUCTS-sample-plants.txt` (five product-rebuilding plants of 12-08..10, sites moved since
re-pointed in the same files). Seconds from each mutant rebuild's `step: so/...` lines (mei, warm copy, 6 cores).
Critical path: the main thread's phases; `early-data` and the early cargo builds run beside it, and `early-builds-wait`
is the main thread waiting for them (ld.so alone ends at ~85 s, before the main thread reaches the wait at ~150 s,
so the wait is ldconfig + localedef).

| plant | reads (tests' sources) | total | placeholders+libresolv | early-builds-wait (ldconfig, localedef) | ldconfig+localedef+utilities | layout | unread share |
|---|---|---|---|---|---|---|---|
| head-nan-open | libc.a; `-lm` | 208.5 | 24.3 | 47.9 | 7.2 | 19.5 | 47% |
| tls-filesz-over | ld.so, libc.so.6, crt1, libc.a | 190.7 | 19.6 | 39.7 | 6.7 | 16.7 | 43% |
| holder-extent | ld.so, libc.so.6, crt1 | 164.0 | 16.6 | 39.0 | 4.6 | 12.9 | 45% |
| sc-null-s | (boundary unit tests: unsure) | 196.5 | 23.2 | 39.7 | 7.1 | 20.3 | 46% |
| fixed-slot | runs `cargo xtask so` (everything) | build failed on the mutant (by design of the plant) | | | | | |

Unread by every sample command: libs (placeholders, libresolv), tools (ldconfig, localedef, utilities), the layout
check. Median share 45% (rule: 25%) -> proceed. Counting only the phases themselves without the wait: 22-25%.
libm (33 s) is read only by head-nan-open (`-lm`), so it is not counted.

## What the code does

- `cargo xtask so --products <set>` (xtask/src/so.rs `Products`, `GROUPS`, `run_so_only`, `partial_refused`): groups
  libc (always in the set), ld, libs, libm, tools; over a finished full set of the same tag, profile, ungrouped layout
  and toolchain (else a full build, reason printed); no import, no cache, no layout check; writes
  `target/niji/.products-baseline` (files whose identity did not change) and a manifest whose profile line names the set.
- plants (xtask/src/plants.rs): `plants_narrow` (cargo tests of named `--test` targets only; text rule
  `affected::products_named`); the command runs under the read watcher on target/niji; a read of a left product, an
  unplaced open or no watcher reruns the plant on a full rebuild (`<id>.so-full.log`), said in the plant's line.
  Baselines now build the first plant's layout last (the leg-2 after job showed a traced plant in the file left the
  copy traced, so nothing narrowed).
- Tests: `a_partial_rebuild_whose_command_reads_a_left_product_runs_again_on_a_full_one`,
  `a_plant_is_narrowed_to_the_groups_its_test_targets_name`, `ordinary_plants_build_ungrouped_and_layout_plants_traced`
  (order). Plants: `handoff/SO-MUTANT-PRODUCTS-plants.txt` (7). Docs: docs/plants.md, docs/architecture.md, CONTRIBUTING.md, D-X.214.

## Before/after (same sample, mei warm copy)

| plant | before (611a2680a) s | verdict | after-2 (dbdff422e) s | verdict | after-4 (3ac2d77f0) |
|---|---|---|---|---|---|
| head-nan-open | 209 | CAUGHT | 276 (full) | CAUGHT | PENDING |
| tls-filesz-over | 196 | CAUGHT | 240 (full) | CAUGHT | PENDING |
| holder-extent | 172 | SURVIVED | 167 (full) | SURVIVED | PENDING |
| sc-null-s | 197 | SURVIVED | 157 (full) | SURVIVED | PENDING |
| fixed-slot | build failed (WARN-NO-MSG) | | not reached (ended) | | PENDING |

after-2 and after-3 narrowed nothing, for two reasons now fixed: the traced baseline was built last (fixed in
46210a59b), and a plant reset that lost dep-info files outside target/niji refused every later partial rebuild (fixed
in 3ac2d77f0). The verdicts were unchanged in both. Expected after-4: head-nan-open full (its `oracle` support
directory names `conformance`), tls-filesz-over and holder-extent `libc,ld`, sc-null-s full (unit tests), fixed-slot
full (traced). Predicted libc,ld rebuild ~85-100 s (libc chain ~75 + crt/ld/manifest; early ld.so ends before it is
waited for) against ~165-195 s: not measured yet. SUPERSEDED: so-mutant-products-xtest (piped, ended),
xtest2/xtest3 (compile error, probe dir; fixed), clippy (dequeued), clippy2 (ok on dbdff422e; the code since adds
two plain statements in plants.rs), after/gate/plants (dequeued unstarted), after-2, gate-2 (ok), after-3, gate-3
(ok), plants-3 (7/7 CAUGHT on 46210a59b).

## Not to redo

Step 0 (above). so-mutant-products-after-2 (head dbdff422e, before the order fix): verdicts unchanged
(CAUGHT, CAUGHT, SURVIVED, SURVIVED) and no plant narrowed (276/240/167/157 s), which is what found the order bug.
mei is the CI gate host: ~/slots/ci_hold=1 holds story jobs while a ci-gate job runs (~20-27 min each); #10079 was
a misreading, corrected in #10080.

## Next step

1. Read mei jobs so-mutant-products-plants-4 (code plants, expect 7 CAUGHT) and so-mutant-products-after-4
   (`grep -oE "rebuilt with the mutant[^,]*, layout [a-z]+, in [0-9]+s|its command \(rc [0-9]+\) [^:]*"
   ~/logs/so-mutant-products-after-4.log`): tls-filesz-over and holder-extent must say `(only libc,ld; ...)`, no
   `read N product(s) left` line expected, verdicts as before. Fill the after-4 column.
2. If after-4 narrows nothing again, find the guard that refused (the `.so.log` head says why when `--products` was
   passed) before any other change; DO NOT LAND until a measured gain exists.
3. Open gap: no plant covers the `niji_clean` reset rule (`r.lost` outside target/niji); a toy test where a reset
   loses a file outside target/niji and the next plant still narrows would let one be planted.
4. FULL: the train's (xtask commands are part of the gate); the direct gate ran the xtask bounded set.
