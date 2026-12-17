# SO-CACHE-NIJI-TEST: the product cache keeps target/niji-test

Branch `task/so-cache-niji-test`, code head `bf0669eba` (on `origin/next` `fecc8bb95`).

## What changed
- A product cache set entry (`xtask/src/so_cache.rs`) now records every regular file of `target/niji-test`
  (`crate::so::TEST_DIR`, new in `xtask/src/so/utils.rs`) as `test file <sha256> <name>`. On a hit the directory is made
  exactly the entry's: a link the entry lacks is removed, each copy is checked by sha256, all before the profile marker.
- Test records are path-checked in `restore_tests`: one name directly in the directory, no `/` and no `..`. A
  hostile record is a miss.
- `SET_MAGIC` is now `niji so set cache 2`, so older entries (no test links) are misses.
- Plants snapshots (`snapshot`/`restore_snapshot`) carry no test links. They serve another tree, and the links name the
  building tree's loader and `libc-by-path.so` by absolute path. A snapshot index with test records is refused.

## Decisions in force
- Store, not rebuild, chosen by time on keke. `cache-restore` took 1.7 s for the whole set with the test links included
  (they are 9.1 MB: libc-by-path.so 7.4 MB, ldd 1.3 MB, 8 small links). The full build's `utilities` step took 7.8 s.
  That step also links the shipped utilities and getconf, so the test-link share alone was not measured. Storing also
  adds 9.1 MB per kept entry (3 kept).
- Coverage of the key: the links come from `csys/util/*.c` (keyed through `tag_covers`), the products in the set, and
  the tree's root, which is in the set key. So an entry is served only to the tree that built it.

## Evidence (keke, role n1)
- On bf0669eba: gate `so-cache-niji-test-gate3` rc 0 and plants `so-cache-niji-test-plants2`
  (1 of 1 CAUGHT: dropping the `restore_tests` call). Superseded on dfb3efcb2: `so-cache-niji-test-gate` rc 0 and
  `-plants` CAUGHT. The precheck then judged them stale because the real-case job had rewritten the role's gencat.c.
  `so-cache-niji-test-gate2` on bf0669eba failed once in `plants::tests::every_build_of_a_run_gets_one_build_tag`
  ("copy 2 is free") with plants2 running beside it. Not in changed code; reported INFORMATIONAL.
- Real case on dfb3efcb2 (behaviour unchanged since: bf0669eba only moves code into a helper)
  `so-cache-niji-test-realcase`, script `~/work/SO-CACHE-NIJI-TEST/realcase.sh`: build A (miss, stored),
  then B (`csys/util/gencat.c` changed; miss, stored), then A again (hit, `so/total 2.2s`). After that,
  `cargo test -p niji-products --test system catalogs_products` passed 3 of 3, without `NIJI_SO_CACHE=0`.

## Open / next
- Nothing open for this story. A possible systemic follow-up: have the product build check that it writes nothing
  outside the directories the cache keeps, so the next new output directory cannot be missed the same way.
