# STARTUP-FAULT-ROWS-EXACT: exact start-up fault rows; the static ratios re-based (D-X.264)

Branch task/startup-fault-rows-exact, stacked on FAULT-COUNT-NOISE-3 (911089dac). Role mei:~/w/s3. Head: see
handoff/reports/STARTUP-FAULT-ROWS-EXACT.json. Rulings: #11998 (coordinator: the mei plant plus the three hosts'
counts from gate logs suffice; cause accepted; re-base with a record).

## Cause of the over-bound ratio (brief item 1)

Every gate log on mei, keke and shiki with the startup-only row, by time (scratch timeline, 398 logs): next's mei
ci-gates read 10 / 29 (345) up to 3a05e4b2b (12-11 18:22Z) and 10 / 28 (358) from 7ae60b5bd (19:05Z) on; branch
gates read 28 or 29 by whether they held that merge (STATIC-DATA-BIN-ROOM-4/-5 read 28 from 14:59Z). The merge
brought 59fe1c9e2 (the `forkmt` modes: page_faults.c links pthread_create), the only change to the probe or its
harness in that range. It changed the reference program, not libniji. At that merge, on all three hosts, every
static reference count moved by one: 29 -> 28 (true), 39 -> 38 (locale, tool), 32 -> 31 (localtime,
localtime + mktime), 7 -> 8 (fork), float 1 unchanged. libniji's counts did not move: 10, 37, 41, 34, 5 in
ci-gate-3a05e4b2b-1797011648 and ci-gate-7ae60b5bd-1797013567 (mei ~/logs). Not a regression and not a trade, so
the bound was re-based, not loosened: each of the six static ratio rows keeps the libniji count it allowed before
(same count passes, one more fails): TRUE 345 -> 358, LOCALE 1103 -> 1132, TOOL 1154 -> 1185, LOCALTIME and
LOCALTIME_MKTIME 1125 -> 1162, FORK 715 -> 625 (tighter in thousandths, the same count). The first-localtime row
over its bound on next (1162 of 1125, 36 / 31) has the same cause: 36 / 32 passed the old bound.

## Exact rows (item 2)

* `TRUE_BOUND =10/10` (static startup only) and `DYN_TRUE_BOUND =52/50` (dynamic, mode true), in
  tests/data/hot_text_bounds.tsv. `check_exact` checks them before the reference probe is linked and panics on
  one fault more, whatever NIJI_FAULT_BOUNDS says. The harness test
  `harness_exact_startup_rows_refuse_one_fault_more_whatever_the_bounds_switch` covers the verdict.
* Counts. Static 10 in every log on mei, keke and shiki since 7ae60b5bd, both profiles. Dynamic fast: 53 in those logs
  (mei ci-gate-a9905c0ed-1797111683, keke trace-layout-reproducible-gate, shiki static-archive-split-3-sec9d), with
  the harness before FAULT-COUNT-NOISE. This head reads 52 on mei (job startup-fault-rows-exact-counts), and
  FAULT-COUNT-NOISE's handoff reads 52 on shiki under the same pinned harness. Both trees hold 59fe1c9e2. Why the
  pinned harness reads one fewer is not shown.
* Release 50 (dynamic) and 10 (static) are taken from keke's and shiki's release logs (earlier harness). They were not measured on this head:
  `NIJI_FULL_PROFILE=1 cargo xtask so` stops at WINDOW-BIN-BYTES ("window bin 6 starts at 0x460400, 1024 bytes
  off a 65536-byte boundary: its first member is not linked"). This story changes no product code, so this is in
  the inherited tree (INFORMATIONAL). If the release count reads under 50, the test prints `lower the bound to <n>`.
* D-X.136's report-only rule: kept for the ratio rows, amended (D-X.264) to exclude the exact rows. A ratio moves
  with the reference (this probe change; a host C library update outside the repo), so a blocking ratio would red
  a host's gates for changes no story made. The dynamic ratio, at about 20% headroom, cannot see one fault.

## Plant (item 3)

handoff/STARTUP-FAULT-ROWS-EXACT-plants.txt, 5 plants: a byte written to a stack page 256 KiB below
`__libc_start_main`'s frame (one more anonymous page; not a data object, so STARTUP-DATA-DECLARED does not stop the
build the way it stops a .bss page), caught by the static and by the dynamic row; plus the off-by-one, report-only
and unmarked-row plants of the harness. On mei only (ruling #11998); the counts on keke and shiki are above.

## Results (mei, role s3)

* Counts `startup-fault-rows-exact-counts` (head e8bdfe4fc, test changes only after): fast startup-only 10 (at
  TRUE_BOUND), dynamic mode true 52, every run identical; ratios 358 of 358, locale 1053 of 1132; release build
  stopped at WINDOW-BIN-BYTES (job rc 1 for that reason only).
* Plants `startup-fault-rows-exact-plants-2`: 5 of 5 CAUGHT (static stack page: "11 page faults > TRUE_BOUND 10";
  dynamic stack page: DYN_TRUE_BOUND; off-by-one; report-only; unmarked row).
* Gate: `startup-fault-rows-exact-gate-5` on the code head 085e618df: static, clippy and every products test
  green (TRUE_BOUND 10 of 10 at its ratchet; ratios 358 of 358, localtime 1162 of 1162); rc 1 only on the xtask test
  `modules::plants::tests::every_build_of_a_run_gets_one_build_tag`, panicking at xtask/src/plants/tests.rs:254
  (`take_warm(..).expect("copy 2 is free")`). It failed in gate-2 (my plants job running) and gate-5 (nothing of
  mine running) and passed in gate-3, gate-4 and gate-6; no other gate log on the Skylake-SP host has it. Intermittent,
  outside this change (no xtask code touched): INFORMATIONAL, not explained here. Earlier reds were mine and are
  fixed: gate and plants (a dropped tab, ff31993a1), gate-3 lab host names (88319a995), gate-4 a home path in
  the report (085e618df).
* Final jobs on the code head 085e618df: gate `startup-fault-rows-exact-gate-6` affected ok; counts
  `startup-fault-rows-exact-counts-2` (fast: TRUE_BOUND 10 of 10, DYN_TRUE_BOUND 52 of 52, at their rows).
* Plants on the final code head: `startup-fault-rows-exact-plants-3`, 5 of 5 CAUGHT.

## Open / not here

* The release build of this tree fails WINDOW-BIN-BYTES (above).
* LOCALTIME's libniji count moves between branches (34 to 38 seen); not examined here.
* The decision views (plan/07-decisions) are train-owned: records-gen output is not committed.

## Next step

Land after FAULT-COUNT-NOISE-3, once the gate and plants named in the report are green. If next's dynamic count
still reads 53 after FAULT-COUNT-NOISE-3 lands, the count is one over the row and the test fails: find out why before changing the row.
