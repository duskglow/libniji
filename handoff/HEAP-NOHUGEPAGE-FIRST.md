# HEAP-NOHUGEPAGE-FIRST handoff (MEM-FOOTPRINT plan item P1, libniji#42)

Branch `task/heap-nohugepage-first`, code head fe77b0e86 (on next 284aa4aa6). Build role mei:~/w/s1.

## What landed on the branch

* `Pages::no_huge(addr, len)` (crates/rt/src/heap.rs), a **required** trait method, so a wrapping page source
  cannot drop the advice silently. KernelPages: `madvise(MADV_NOHUGEPAGE)`, result ignored (advice; EINVAL without
  THP). OwnPages and ForeignPages forward it; the test sources in s01_startup_clauses.rs have no-op bodies.
* The heap calls it on the whole first reservation (tables + first cache chunk + first segment: one VMA, so the
  advice does not split it), on each later segment's mapping (`map_later_segment`) and on each growth step
  (`grow_segment`, so the step merges with its segment again). Large blocks are not advised.
* Decision D-3.36 (issued by the service; D-3.35 belongs to another story).
* Tests: `every_segment_byte_is_advised_against_huge_pages` (FakePages: every byte of every segment covered,
  contiguous; first reservation advised whole and at once; large blocks not advised);
  `a_new_segment_carries_no_huge_pages_in_its_vm_flags` (real KernelPages in the test process: smaps `nh` on the
  first segment, its growth and a later segment); `heap_meta_products::a_bare_program_starts_without_huge_heap_pages`
  (static probe `oracle/heap_start_footprint.c` stopped with SIGSTOP after malloc(1) and a printf: R1 = heap mapping
  `nh` and no anonymous mapping that holds an aligned 2 MiB range without `nh`; R2 = smaps_rollup Private_Dirty
  <= `crates/core/tests/data/start_private_dirty.kb` (not under crates/products/tests: every directory there is a test area), 432 kB = 416 measured + one 16 kB step).
* Plants: handoff/HEAP-NOHUGEPAGE-FIRST.plants (5: each call dropped, the wrong range, the boundary advice dropped).

## Decisions in force / deviations from the plan

* R2 measures at a self-stop after the first allocation, not at `exit_group` by ptrace (no `unsafe`/pre_exec in a
  test crate); for a bare program the exit path adds no mapping. Static program only, for R1 and R2 alike; the
  dynamic program (through the products' loader) the plan names for both rows is not written yet.
* R2 bounds the whole process's `Private_Dirty` (`smaps_rollup`: 416 kB measured, bound 432 kB), not the plan's sum
  over anonymous and writable private mappings (§4.1: 52 kB anonymous for static `hello`), so its bound is looser
  than the plan's.
* THP `always` before/after was not re-measured here: no `always` host (#13047) and no budget for the scratch
  `MADV_HUGEPAGE` build. Before = the plan's 2056 kB; after = kernel docs (admin-guide/mm/transhuge: `always`
  excludes VM_NOHUGEPAGE regions), so the 40 kB `madvise`-host value; marked unmeasured in the report.

## Open

* Coordinator: please request a Yohane desktop run of the staged products (per-process `AnonHugePages` from
  smaps_rollup should fall by 2048 kB per libniji process; plan §4.2).
* Next steps: dynamic R1 and R2 rows; P2 (park releases) on top of this; P4 needs `no_huge`'s inverse (`MADV_HUGEPAGE`).

## Do not redo

Placing the advice inside KernelPages::map_room/grow was not taken: P4 must decide per range in rt, so the policy
lives in rt and the boundary only executes it.


## Leg 2: the release start-up layout red, fixed forward (code head fe77b0e86)

* Cause: on the merge base 284aa4aa6 release window bin 0 had 56 bytes of headroom (64456 of 64512). The head's
  advice grew the two inlined copies of the first reservation (first_cache +25, refill +46) and added
  `niji_sys_madvise` (12): a tool-mode member moved to bin 1, so mode `tool` touched 3 windows > 2.
* Fix: `first_reservation` keeps its already-done test inline; the body (mapping, advice, tables) is one
  `#[cold] #[inline(never)]` copy, `map_first_reservation`. Release bin 0 against the base plan: 64456 -> 64392
  bytes (first_cache 1602 -> 1377, refill 3511 -> 3320, + map_first_reservation 287, + niji_sys_madvise 12);
  bins 1 and 2 unchanged in bytes and members; `tool` 2/2 again. Base plan: mei
  ~/work/HEAP-NOHUGEPAGE-FIRST/base/layout-bins-release.tsv (job hnf-bins-base); head copy beside it.
* Gate hnf-gate5 (green, head fe77b0e86): `NIJI_FULL_PROFILE=1 cargo xtask so` (with NIJI_LAYOUT_BASE_BINS),
  `NIJI_FULL_PROFILE=1 cargo xtask nextest --test hot_text_products` (exact start-up fault rows green),
  `cargo xtask so`, `cargo xtask affected --run`, `cargo xtask test`. Plants hnf-plants4: 5/5 CAUGHT
  (handoff/HEAP-NOHUGEPAGE-FIRST-plants.txt).
* Counts (hnf-counts on head vs hnf-counts-base on 284aa4aa6; malloc rows vs hnf-counts-base-malloc), libniji
  instructions: startup_instr_printf 60126 -> 60155 (+29: the first allocation's madvise call, user side);
  startup_instr_c, _setloc, _wctype unchanged; startup_kinstr_c 141208 -> 140964 (no madvise there; noise).
  cbench_hot: no row slower (28 rows -0.1 to -2.2). cbench_malloc: 13 of 15 rows unchanged; lifo_batch64 -0.2, realloc_grow_16step 5732.5 -> 5732.6 (+0.1 per call, not
  traced: probably the advice on a segment growth step, amortised). The kernel
  cost of the one madvise(MADV_NOHUGEPAGE) per process is not measured (no kernel-instruction row for an
  allocating program).
* The dynamic libc.so window bins still report tool 3/2 etc.: non-blocking there, as on the base.

## Exact next step

Land as is. Follow-ups (not this story): the dynamic R1 and R2 rows; a THP `always` measurement or the Yohane desktop run;
P2 on top; P4 needs `no_huge`'s inverse.
