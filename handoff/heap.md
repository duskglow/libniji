# HEAP-PARK-RELEASE handoff (leg 4: start-up red analysed, counts; HEAP-PARK-RELEASE-2)

Branch `task/heap-park-release-2` (continues `task/heap-park-release`). Role mei:~/w/s1.
Code head 9b9981554 (`park_cache` `#[cold] #[inline(never)]`); later commits: this note and the report only.

## Decisions in force
- Rulings #13082, #13117, #13121 (option a) and the coordinator note: the fix-forward is done in this story.
- Design (D-3.33 rewritten): at park, after `drop_large` and `collect`, `Heap::cool(k, keep_empty * SLAB)`
  keeps each empty current slab current, in class order, while the bytes below the touched frontiers fit
  in the budget; other empty ones go to the shard; one with live blocks is retired and listed. The cache
  parks as `PARKED_WARM`; only a shard's pool head may be warm (`take_warm` cools the previous head);
  `trim` cools every warm cache.
- `park_cache` is out of line and cold: it was inlined into `Heap::park` and `park_others` (fork child).
- Bench row `cbench_malloc thread_churn` (budgets.tsv): `ctr` line = all instructions (col 3) and user
  instructions (col 7) per create+join pair; `flt` line = minor faults per pair (stderr of the bench binary;
  xtask's table does not show `flt` yet: tooling follow-up).

## Start-up page-fault red (dynamic `true` 48 > 47): layout jitter, not start-up code
- Merge base 08de4d432 on mei: true / locale / tool = 47 / 69 / 74. This head: 48 / 70 / 75 (every run identical).
  Moving `park_cache` out of line did not change it.
- Cause (libc.so.6 `size -A`, base vs head): `.text` 3993417 -> 3996745 (+3328, cold heap code). At the base,
  `.text`+`.plt` ends at 0x3EEF80, 128 bytes before the page `.niji_ro_lead` (4096) fills ahead of
  `.startup_ro` (64 KiB aligned, 0x3F0000). The growth crosses into that page; the lead becomes 0 and every
  mode reads one page more. Any >128-byte libc text growth on the base does the same (§9 START-UP LAYOUT
  JITTER, ruling #4347): no new code runs at start-up (`cool`, `park_cache` run at thread exit only).
  Bounds unchanged; the story waits for the layout fix as §9 says.

## Results (mei)
- Burst probe (8 concurrent threads like `churn_body`, joined; smaps_rollup Private_Dirty delta):
  base libniji +948..960 kB, head +596 kB (direct run), glibc +292 kB. The head job run showed
  before-threads 1.3 MB (not seen in a direct run nor at the base; unexplained, recheck).
- thread_churn per pair, static: see the report (`impact`); base libniji user 5277 / all 83972 / 1.0 fault,
  glibc user 15611 / all 81644 / 0.001 faults.

## Jobs on code head 9b9981554 (mei)
- heap-park-release-2-plants-3: 6/6 CAUGHT (/mnt/zram/claude/HEAP-PARK-RELEASE-2/plants-3/results.txt;
  copy it over handoff/HEAP-PARK-RELEASE-2-plants.txt if it differs).
- heap-park-release-2-gate2 (gate.sh: affected --run, then test-step tests-interposed, both always run):
  tests-interposed rc 0 (heap_threads 137/137, incl. a_new_thread_takes_over_a_parked_cache). affected rc 1:
  hot_text dynamic true 48 > 47 (above), and gencat/iconv transcripts + catalogs_from_both_gencats: exit 127,
  "libc-by-path.so: NIJI_PRIVATE build tag differs from the dynamic loader's". Likely a stale
  target/niji-test after the role switched base -> head trees (base jobs heap-park-release-2-base,
  -basecounts ran there); not verified.
- heap-park-release-2-counts2 (counts.sh head, queued after the gate): thread_churn compare + direct
  ctr/flt lines + burst; log ~/logs/heap-park-release-2-counts2.log. Base: ~/logs/heap-park-release-2-basecounts.log.
- Scripts: mei ~/work/HEAP-PARK-RELEASE-2/{measure,counts,gate}.sh, burst.c, base-prod/ (base libc/ld.so).

## Next steps, in order
1. Read counts2 (head) next to basecounts; put before/after/glibc (user, all, faults per pair, burst) in the
   report's `impact`.
2. Confirm the gencat/iconv reds are the stale niji-test: resync head, `rm -rf target/niji-test` on the role
   is NOT needed if `cargo xtask affected --run --only <those tests>` rebuilds; rerun just them (job
   heap-park-release-2-gate3 via gate.sh or `affected --run --only`). If they pass, they are SUPERSEDED.
3. Hand back `INCOMPLETE: LAYOUT-JITTER` (§9) with the numbers above, report json, handback-check.
## Not to redo
Heap design, tests, plants (6/6), the base measurements above.
