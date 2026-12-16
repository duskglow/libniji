# HEAP-NOHUGEPAGE-FIRST handoff (MEM-FOOTPRINT plan item P1, libniji#42)

Branch `task/heap-nohugepage-first`, code head 92d841442 (on next 284aa4aa6). Build role mei:~/w/s1.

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
  test crate); for a bare program the exit path adds no mapping. Static program only; the dynamic row (through the
  products' loader) is not written yet.
* THP `always` before/after was not re-measured here: no `always` host (#13047) and no budget for the scratch
  `MADV_HUGEPAGE` build. Before = the plan's 2056 kB; after = kernel docs (admin-guide/mm/transhuge: `always`
  excludes VM_NOHUGEPAGE regions), so the 40 kB `madvise`-host value; marked unmeasured in the report.

## Open

* Coordinator: please request a Yohane desktop run of the staged products (per-process `AnonHugePages` from
  smaps_rollup should fall by 2048 kB per libniji process; plan §4.2).
* Next steps: dynamic R2 row; P2 (park releases) on top of this; P4 needs `no_huge`'s inverse (`MADV_HUGEPAGE`).

## Do not redo

Placing the advice inside KernelPages::map_room/grow was not taken: P4 must decide per range in rt, so the policy
lives in rt and the boundary only executes it.
