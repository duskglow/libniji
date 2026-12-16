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

## State at the end of leg 1 (head of this note's commit; code head 8d433107b)

* Green on mei: affected direct tier (gate4: all suites), `cargo xtask test` (gate4), plants hnf-plants3 (5/5
  CAUGHT). Superseded: hnf-gate (clippy), hnf-gate2 (corpus tests ran with no products: stale products, green
  in gate3), hnf-gate3 (products_area: a `data` dir under crates/products/tests; moved), hnf-plants, hnf-plants2
  (older heads). Baseline counts on 284aa4aa6: mei ~/work/HEAP-NOHUGEPAGE-FIRST/base/counters-cbench_*.tsv
  (job hnf-counts-base).
* **RED, §9 start-up check:** `NIJI_FULL_PROFILE=1 cargo xtask so`: WINDOW-BIN-BYTES: mode `tool` touches 3
  windows > its budget 2 (bins 0, 1 and 2; bin 2 is the locale/rebind/strings bin; bin 0 has 63496 of 64512
  bytes). `no_huge` is inlined (no member of its own); the added bytes are in the heap's first-allocation
  members of bin 0 (`first_cache`, `new_segment` paths), so a tool-mode member probably moved bins.

## Exact next step

1. Base bins: on a clean worktree at 284aa4aa6 synced to the role, `NIJI_FULL_PROFILE=1 cargo xtask so`, keep
   `target/product/release/layout-bins.tsv` (and fast). Then on the head: `NIJI_FULL_PROFILE=1
   NIJI_LAYOUT_BASE_BINS=<that file> cargo xtask so`: the red names the members new or grown.
2. Fix forward (§9: start-up code goes cold): move the advice call out of the inlined first-reservation path into
   the `#[cold] #[inline(never)]` side, e.g. advise inside `map_later_segment`/`grow_segment` as now, and for the
   first reservation call one cold out-of-line helper (`advise_segment`) so the hot members of bin 0 keep their
   bytes; check `layout-bins.tsv` start-up bins did not grow against the base.
3. Rerun the gate chain (`cargo xtask so && cargo xtask affected --run && cargo xtask test &&
   NIJI_FULL_PROFILE=1 cargo xtask so && NIJI_FULL_PROFILE=1 cargo xtask nextest --test hot_text_products`),
   plants (handoff/HEAP-NOHUGEPAGE-FIRST.plants), then counts: `cargo xtask bench --counters-only --niji-only
   --runs 1 --only cbench_startup,cbench_hot` against the baseline files above.
