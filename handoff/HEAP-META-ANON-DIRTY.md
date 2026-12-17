# HEAP-META-ANON-DIRTY

Branch task/heap-meta-anon-dirty, head: see the report (handoff/reports/HEAP-META-ANON-DIRTY.json).

## What changed
`heap_meta_products::a_bare_program_starts_without_huge_heap_pages` (R2) now reads smaps_rollup `Anonymous` instead
of `Private_Dirty`. The old measure also counted the probe's own file pages while they were dirty in the page cache:
on a tmpfs target always, on ext4 until writeback. The bound file is renamed
`crates/core/tests/data/start_anonymous.kb` and lowered from 432 to 64 kB (52 measured + one 16 kB step). D-3.36 and
docs/plans/MEM-FOOTPRINT.md row R2 now say which quantity is bounded (coordinator yes, brief note 12-17T08:08Z).

## Why Anonymous, not the sum of Private_Dirty over writable private mappings
Both leave out the text. Anonymous is one line in the rollup the test already reads. It counts the pages the
process dirtied itself (heap, stack, COW copies of .data), and the file's page-cache state cannot change it.

## Evidence (keke n2, Zen 1, products from `cargo xtask so` at 7661fba7e; job heap-meta-anon-dirty-measure)
5 runs each, Anonymous / Private_Dirty in kB:
- probe on tmpfs, freshly linked by the test (no sync): 48-52 / 408-412
- copy on ext4, freshly written (no sync): 48-52 / 408-412
- the same copy after sync: 48-52 / 48-52
The test itself on the tmpfs target right after linking: "Anonymous at the end of start: 48 kB", pass.
The same value within 4 kB in every state (the brief asked for within 8).

## Plants
handoff/HEAP-META-ANON-DIRTY-plants.txt: the probe dirties 32 kB more heap at start (80-84 > 64), so the test must fail.
Caught: "the start dirtied 80 kB > 64 kB" (plants-2). Under the old measure 316 + 32 < 432 on mei would have passed.

## Not changed
- tools/snapshot/allowed.toml A-117 is bound to serial 2026-12-17.1 only. It records that run and does not match
  later serials, so it needs no edit. heapnode compares only test names (`results` regex) and does not parse the
  value line.
- The tracked plan/07-decisions views are train-owned: `cargo xtask records-gen` leaves them for the train.
- MEM-FOOTPRINT R2's planned dynamic figures (148/184 kB) were Private_Dirty-era numbers for tests that do not exist
  yet. They need re-measuring as Anonymous when those tests are written.

## Next step
None beyond landing. Then #173's known-red can close.
