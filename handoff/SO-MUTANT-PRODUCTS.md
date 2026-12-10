# SO-MUTANT-PRODUCTS: rebuild only the products a plant's command reads (handoff, leg 3 = SO-MUTANT-PRODUCTS-2)

Branch `task/so-mutant-products-2` (leg 2's branch `task/so-mutant-products` plus this leg; from origin/next 611a2680a).
Code head 62cb93172 (this note and the report on top). Role mei s1.

## What leg 3 found and fixed

Leg 2's after job (so-mutant-products-after-4, head 3ac2d77f0) narrowed only its first eligible plant:
tls-filesz-over rebuilt `libc,ld,libs` in 98 s, then holder-extent rebuilt everything (176 s). Cause: the partial build
keeps target/niji, and `placeholders::remove_stale` rewrote `target/niji/.placeholders` with `fs::write` on the inode
the plants reset holds a hard link to; the reset cannot put it back (`1 rewritten in place removed
(target/niji/.placeholders ...)`), so `niji_clean` went false and every later plant in that copy rebuilt in full. A full
build never shows it: `clear_products` empties target/niji first, so each write makes a new file.

Fix (f3842708a): the manifest is written under `so::tmp_name` and renamed into place (`so::publish_verbatim`).
Probe job so-mutant-products-2-inplace (full ungrouped build, then `so --products libc,ld,libs` and `libc,tools`):
no other products-directory file rewritten in place. Its two other hits (locale-charmaps/GBK.gz,
locale-sources/translit_shared) are recycled inode numbers: locale-sources is removed and rewritten whole, and in a
plants copy the snapshot's hard links keep the old inodes alive, so they cannot recur there (after-2 below: 0 lost).
`libc,libm` was not probed: a partial over a partial is refused by design (it built in full from the cache).

Tests: `a_product_dropped_from_the_tables_is_removed` keeps a hard link to the old manifest; the toy test
`a_partial_rebuild_whose_command_reads_a_left_product_runs_again_on_a_full_one` now also rewrites target/dep.d in place
each build, so a reset loses a file outside target/niji and the next plant must still narrow (leg 2's open gap 3).

## Before/after (handoff/SO-MUTANT-PRODUCTS-sample-plants.txt, mei warm copy; seconds of the mutant rebuild)

| plant | before (611a2680a) | after-4 (3ac2d77f0, leg 2) | after-2 (62cb93172, this leg) | verdict (all runs) |
|---|---|---|---|---|
| head-nan-open | 209 | 188 (full) | 168 (full: `oracle/` names conformance) | CAUGHT |
| tls-filesz-over | 196 | 98 (libc,ld,libs) | 88 (libc,ld,libs) | CAUGHT |
| holder-extent | 172 | 176 (full: the bug above) | 74 (libc,ld) | SURVIVED |
| sc-null-s | 197 | 168 (full: unit tests) | 158 (full: unit tests) | SURVIVED |
| fixed-slot | build fails (WARN-NO-MSG) | 1038 (traced, full) | 1024 (traced, full; fails by design) | WARN-NO-MSG |

No stale-read rerun (`so-full`) in after-2. Wall seconds on a shared host, not a timing host: the gain is the work
not done (placeholders, libresolv, libm, ldconfig, localedef, utilities, layout check), about half of each rebuild.

## Jobs (mei)

so-mutant-products-2-gate-2 (ok, direct tier; FULL: the train's, xtask commands are part of the gate),
so-mutant-products-2-plants-2 (9/9 CAUGHT: this leg's 2 plus leg 2's 7, re-proved because the toy test changed;
results in handoff/SO-MUTANT-PRODUCTS-2-plants.txt), so-mutant-products-2-after-2 (the table; rc 1 from the sample's own verdicts, the same as before the change, so it is evidence, not in JOBS).
SUPERSEDED: so-mutant-products-2-gate, -plants, -after (dequeued before starting, to sync the plants file).

## Not to redo

Step 0 (leg 2 note in git history of this file). The in-place probe. The cause of after-4's full rebuilds.

## Open / next step

1. Land: nothing is pending in this story. holder-extent and sc-null-s SURVIVED in every run, before and after: their
   plants are leg-2 samples of other stories, not this story's to fix.
2. Possible follow-up (not started): sc-null-s-style commands (`cargo test -p <crate> -- <filter>`, unit tests) always
   rebuild in full; narrowing them needs a reads rule for unit tests (a crate's src/ text), with the watcher as the net.
