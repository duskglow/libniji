# HEAP-START-FOOTPRINT handoff (leg 1 → leg 2)

Branch `task/heap-start-footprint`, head = the commit that adds this file (code at a32f1c490). Merge base 6b761cb1e.
Role keke:~/w/n1 (synced to the head). Brief: state/briefs/HEAP-START-FOOTPRINT.md.

## What is built (crates/rt/src/heap.rs, D-3.35 reserved)

* Packing area: `AREA` 8 KiB at the start of the first reservation's segment slab 0, claimed on the first area
  block (`area_claim`, cold): the spare segment's slab 0 while it is unregistered (`take_slab` then skips slab 0),
  else a slab of the shard. A process whose first small allocations run shared never claims it (no slab lost; this
  is why the existing slab-count tests stay green).
* Taken in `alloc_slow` only when the class has no current slab and `mode::now()` is `Alone`
  (`area_take`, inline(never)); classes up to `AREA_BLOCK_MAX` 1 KiB, alignment <= 16. A class takes at most
  `AREA_TAKES` 8 area blocks (reuse included), then its slab. Reuse: the class's latest freed area granule in the
  cache's unused class word 7 (`K_AREA`), O(1).
* Map out of band: one byte per 16-byte granule (class + 1, bit 7 live) at the end of the first reservation's table
  page (512 B; the page had 512 B free). free/usable/realloc reach area blocks through the `Loc::Large` branch (slab
  0's descriptor is 0), so the fast paths are unchanged. stats count live area blocks.
* Test: `the_young_heap_packs_small_classes_into_one_area` (crates/rt/tests/heap_and_sync.rs), uses the self-test
  hook `Heap::alloc_alone`. Plants: handoff/HEAP-START-FOOTPRINT-plants.txt (9 plants, one per new check: unaligned,
  double free, class lookup, slab-0 skip, one-thread gate, bound, stats, reuse slot, take cap). Not yet run on this
  head (a run on the earlier head was stopped).
* Differences row: docs/differences.d/behaviour/small-blocks-allocated-while-the-process-has-one-thread.md.
  Black-box probe (glibc 2.39 system): malloc(24), malloc(100), malloc(16) land 32 and 112 bytes apart; libniji base
  262144 apart, head 32/112.

## Measured (keke, perf stat, median of 5; FIRST version: scan reuse, no take cap)

Scripts on keke: ~/work/HEAP-START-FOOTPRINT/{prod.sh,faults.sh} (copies in scratch). Products: ~/work/HEAP-START-FOOTPRINT/base
(merge base, job heap-start-footprint-so-base, kind baseline, green) and .../head (first version). faults.sh rewrites
the kit binaries' absolute products path to a same-length symlink (as DYN-START-FAULTS §1). Log: ~/logs/heap-start-footprint-counts-2.log.

| row | base faults | head faults | base instr:u | head instr:u |
|---|---|---|---|---|
| ls en / C | 172 / 151 | 166 / 147 | 593120 / 502867 | 594657 / 500912 |
| sed en / C | 171 / 152 | 168 / 145 | 673956 / 581156 | 680844 / 579462 |
| bash en / C | 195 / 175 | 190 / 172 | 755452 / 669184 | 756532 / 667490 |
| gawk en / C | 215 / 192 | 211 / 185 | 966019 / 840327 | **1040362 / 908597** |
| du -s tree | 446 | 389 | 11116599 | 11251077 (+1.2%) |
| ls -lR tree en | 421 | 414 | 120315026 | 120330168 |
| sort -k1,1 en | 41441 | 41439 | 6941438122 | 6941413689 |

Faults -3 to -7 per start (about 5, not 7). gawk +74K instructions (the scan per re-allocation and slow frees);
the take cap and O(1) reuse in a32f1c490 target it: MEASURE before anything else.

## Open

1. Full-profile layout contract WINDOW-BIN-BYTES red on the first version: windows per mode `tool 3/2` (bins 0/1
   within 120/244 bytes of full). Recheck on this head (`prod.sh head` = `NIJI_FULL_PROFILE=1 cargo xtask so`);
   if still red, shrink the start-up text (`area_take` is the only new start-up function; `area_claim` is cold) and
   diff layout-bins.tsv against the base (§9).
2. Write the D-3.35 row in plan/07-decisions/s03-memory-allocation.md (area 8 KiB: the table page's free 512 B holds
   its map; 1 KiB block max; 8 takes per class; lifetime: while one thread; trade-off: cross-class adjacency in the
   area, metadata out of band) with the final numbers; a release-notes fragment docs/release-notes.d/HEAP-START-FOOTPRINT.md.

## Exact next steps

1. On keke: `~/bin/jobrun --script ~/work/HEAP-START-FOOTPRINT/prod.sh heap-start-footprint-so-head2 build head2 < prod.sh`,
   wait; check the log's `windows per mode` line. Then `faults.sh base head2` as job heap-start-footprint-counts-3.
   Bars: start-up instructions <= base on every row, faults lower.
2. If gawk/sed instructions are still above base: lower `AREA_TAKES` (4) or measure which path costs.
3. Gate: `cargo xtask affected --run`, plus §9: `cargo xtask test` and
   `NIJI_FULL_PROFILE=1 cargo xtask so && NIJI_FULL_PROFILE=1 cargo xtask nextest --test hot_text_products`.
   Plants: `cargo xtask plants handoff/HEAP-START-FOOTPRINT-plants.txt --dir /dev/shm/claude/HEAP-START-FOOTPRINT/plants-2 --timeout 600`.
4. clippy/static via `cargo xtask precheck`; report json handoff/reports/HEAP-START-FOOTPRINT.json; hand back.

SUPERSEDED jobs (earlier heads): heap-start-footprint-so-head (layout red), heap-start-footprint-counts (loader path
wrong), heap-start-footprint-plants (stopped). The merge-base worktree is in the scratch dir (`base/`); remove it
with `git worktree remove` at the end.
