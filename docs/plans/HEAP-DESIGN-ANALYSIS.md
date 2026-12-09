# HEAP-DESIGN-ANALYSIS: is there an underlying allocator design we missed?

Research report (no code change; story HEAP-DESIGN-ANALYSIS). Premise (owner 12-09, discussion): libm was built function
by function to probed specifications and never designed across its operations; a subsystem with one core and many entry
points may share that gap. The allocator serves `malloc`, `calloc`, `realloc`, the internal allocations and the thread
caches from one core (`crates/rt/src/heap.rs`, base b2af8d87f). The queued stories treat its known gaps as local:
HEAP-GROWTH-IN-PLACE (large-block growth copies), LS-HEAP-FOOTPRINT (`ls -l` +42 heap pages) and issue #21 (address
space). This report checks that.

**Answer in one paragraph.** Partly yes, and it is not a hydra like libm. Speed is sound: libniji runs fewer user
instructions than stock glibc on every kit program measured (0.64x to 0.94x, table M4), and the fast paths are already
ahead (saturation register §4: 111 vs 135 instructions per `malloc`+`free` pair). The footprint gaps are not
independent, though. Four of the five share one root: the **256 KiB single-class slab owned by one thread** is the unit
of placement, of metadata, of growth and of release all at once. Two queued stories are mis-scoped by that.
(1) On the Zen 1 build host, `du`'s extra pages are `memmove` first touches inside **slab** windows (mid-size blocks moving class to
class), not large-block growth: large blocks already grow by `remap` (heap.rs:2319). Three layered `realloc` heuristics
(REALLOC-FUSE, HEAP-REUSE, REALLOC-GROW) exist only because a slab block cannot grow past its class. One growth design
(candidate G below) replaces them and is what HEAP-GROWTH-IN-PLACE should build. (2) LS-HEAP-FOOTPRINT's +41 anonymous
pages per `ls -lR`: 13 are segment metadata (12 local-bitmap pages and the head page) and the rest is per-class tails
and rounding. Its acceptance (row <= 1.10, about 5 pages per run) is reachable by a local metadata fix (candidate M).
Removing all 42 pages is not, because a page per class in use is inherent to segregated storage. The other gaps
(rounding above 1 KiB, no automatic return of memory to the kernel) are parameters and policies on the same structure.
No rebuild is needed. The size-class layout, the segment strategy and out-of-band metadata hold up; growth and
metadata sizing need the cross-cutting designs below.

## 1. The map (base b2af8d87f)

| Path | Where | What it does | Footprint consequence |
|---|---|---|---|
| Size classes | heap.rs:337 (`CLASSES`, 56; D-3.26) | 16 B steps to 128, 8 per doubling to 1 KiB, 4 per doubling to 64 KiB; capped at 64 classes by the free path's masked table (heap.rs:398) | rounding waste <= 12.5% to 1 KiB, <= 25% above (M1) |
| Slabs | heap.rs:164-167, 186 | 256 KiB, one class, 63 per 16 MiB segment; blocks found by offset and a bitmap of 16-byte granules (2 KiB per slab) | each class in use per thread starts its own pages; 256 KiB of address space per class per thread |
| Segment metadata | heap.rs:205-222 (D-3.15) | head page (63 head lines), then 63 local bitmaps of 2 KiB, then 63 remote bitmaps; data from 256 KiB | two slabs share a bitmap page, whatever their class needs (a 1 KiB class needs 32 B of bitmap) |
| Thread cache | heap.rs:263-330 (D-3.11, D-3.16) | 496 words per thread: per class the current slab, hint word and partial list; 32 slab hints; 4 kept large blocks | one page per thread; caches parked and reused at thread exit |
| Segment growth | heap.rs:195-202, 1100-1147 (D-3.22, D-3.24, D-3.29) | first segment maps 16 slabs, later ones grow in place by doubling up to 8 slabs | issue #21 address space, already bounded |
| Large blocks | heap.rs:1642-1780 (D-3.13) | over 64 KiB: a mapping each, open-addressing table; up to 4 blocks / 64 MiB kept dirty per thread for reuse | page-granular, no rounding beyond the page |
| `realloc` | heap.rs:2159-2350 (D-3.17) | same class: in place; small: move to the class of a forecast (x2 to 1 KiB: `forecast` 2260; x4 from 2 KiB: `forecast_mid` 2274); large: `remap` (2319) | every class change of a growing block is a copy to fresh pages in another slab; the old pages stay resident |
| `calloc` | boundary heap.rs:905-921; heap.rs:1442 | small blocks are always reported not zeroed and filled; fresh large mappings skip the fill | measured neutral (M1 `calloc` rows) |
| Return to the kernel | heap.rs:1178 (`release_slab`), 2354 (`trim`) | an emptied slab returns to its shard with its pages resident; only `malloc_trim` discards them | resident memory never shrinks on its own (M1 `freeall`) |

## 2. Measurements

All on the Zen 1 build host (AMD EPYC 7551, 60 CPUs, Linux 6.8.0-151, Ubuntu glibc 2.39-0ubuntu8.9), deterministic counters only (faults,
instructions, resident and virtual size). libniji is the workload kit and products of 20ab6d4fb (cached in
the build host's `~/wl/{kit,products}/20ab6d4fb...-release{,-dyn}`). Its heap differs from base b2af8d87f only in
`grow_segment`'s refused-step fallback (`git diff 20ab6d4fb b2af8d87f -- crates/rt/src/heap.rs`), which runs only
when a growth is refused. Stock is the installed glibc and the kit's glibc build of the same programs.

### M1. Black-box probe: one shape per process, deltas around the measured part

The probe (`hp.c`, a 60-line C program; the build host's scratch `~/tmp/heapda/`, run by `run.sh`) is compiled once with
`gcc -O2`. It runs directly for stock and through `<products>/ld-linux-x86-64.so.2 --library-path <products>` for
libniji. Each mode does one `malloc(1)` first (so first-use set-up is outside the delta) and reports the minor faults
(`getrusage`) and VmRSS/VmSize deltas around its work. Every block is written in full.

| Mode | What | stock faults | libniji faults | libniji/stock | libniji VmSize delta (stock) |
|---|---|---|---|---|---|
| fill 16..136 | 4 MiB of one size | 2055 / 1372 / 1236 / 1145 / 1154 / 1091 | 1047 / 1393 / 1255 / 1164 / 1173 / 1109 | 0.51 to 1.02 | 2 MiB (4 to 8 MiB) |
| fill 264 / 520 / 1100 | rounding to 288 / 576 / 1280 | 1062 / 1047 / 1050 | 1142 / 1159 / 1220 | 1.08 / 1.11 / 1.16 | |
| fill 2100 / 4500 / 9000 | rounding to 2560 / 5120 / 10240 | 1037 / 1034 / 1032 | 1278 / 1195 / 1199 | **1.23** / 1.16 / 1.16 | |
| fill 33000 / 70000 / 140000 | | 1030 / 1016 / 1022 | 1169 / 1080 / 1033 | 1.13 / 1.06 / 1.01 | |
| spread 1x12 | one block of each of 12 sizes <= 1 KiB (12 classes) | 8 | 34 | +26 pages | 0 (0) |
| spread 1x45 / 4x45 | 45 sizes to 64 KiB, 1 or 4 blocks each | 136 / 524 | 188 / 599 | +52 / +75 | **6 MiB (0.46 / 2 MiB)** |
| grow +256 B to 256 KiB | `realloc` each step, writing the new tail | 104, 2 moves | 127, 12 moves | +23 | |
| grow x1.25 to 200 KB | | 97, 2 moves | 122, 12 moves | +25 | |
| grow x1.5 / x2 to 8 MiB | | 3023 / 2088 (7 / 6 moves) | 3043 / 2095 (15 / 11 moves) | 1.01 / 1.00 | |
| churn 100000 x 16..216 | 1M random replacements | 3262 | 3563 | 1.09 | 12 MiB (13 MiB) |
| churn 20000 x 16..4016 | 200k random replacements | 10366 | 11832 | 1.14 | 49 MiB (41 MiB) |
| calloc 64 / 1000 / 8000 | 2-4 MiB, first byte written | 647 / 1039 / 1033 | 531 / 1073 / 1072 | 0.82 / 1.03 / 1.04 | |
| freeall 3000 | 8 MiB allocated, all freed: RSS left | 276 KiB | **8888 KiB** | | |
| freeall 200000 | 40 blocks of 200 KB, all freed | 128 KiB | 1172 KiB (4 kept, D-3.13) | | |
| threads 32 parallel | one `malloc(64)` per thread | 64 | 124 | about +2 pages per live thread | |

### M2. Where the pages go: fault data addresses, one run each

`perf record -e page-faults -c 1 -d` then `perf script -F comm,addr,ip,sym --show-mmap-events`. A classifier
(`fa.py`, scratch) assigns each fault to its mapping. For libniji it splits anonymous faults inside a 16 MiB window
holding a segment head (found from the head-page faults) by offset: head page, local bitmaps (4 KiB to 130 KiB), remote
bitmaps, slab data. Commands as the kit runs them, once, from `~/wl/work` (that host's `tree`).

| Command | stock total | libniji total | libniji heap breakdown | top libniji touchers (addr2line on the kit binary) |
|---|---|---|---|---|
| `LC_ALL=en_US.UTF-8 ls -lR tree` | 300 (anonymous incl. brk heap: 232) | 350 (anonymous: 273, **+41**) | slab data 223 in 26 slab windows; **local bitmaps 12; head 1**; other anonymous 37 | `memset` 146 (stock's top toucher is ls's own code, 134 faults at one address), `move_avx2` 20, `memmove` 10, `Heap::refill` 12 (the bitmap pages) |
| `du -s tree` | 323 | 369 (+46) | slab data 304 in 18 windows (6 with 9+ pages); local bitmaps 9; head 1; other 8 | **`memmove` 276** of the 304 slab-data faults: copies into fresh slab pages |
| `tar -cf /dev/null -C tree .` | 141 | 189 (+48) | slab data 80; local bitmaps 15; head 2; other 14 | `fill_avx2` 31 (`calloc`/`memset`), `memmove` 7, `move_avx2` 6 |
| `LC_ALL=C sed -E ... words.txt` | 84 | 114 (+30; static vs dynamic image pages differ too) | slab data 39 in **25 windows (21 of them 1 page)**; local bitmaps 13; head 1 | `fill_avx2` 13, `refill` 13 |
| probe spread 1x12 | | | slab data 15 in 15 windows (1 page each); local bitmaps 8; head 1 | |
| probe grow +256 B | | | slab data 40 in 12 windows (one per class moved through); bitmaps 6 | |

### M3. What the per-class cost is

Each class a thread uses costs one slab window: at least one data page, half a local-bitmap page (two 2 KiB bitmaps
per page, whatever the class needs) and a partial last page. spread 1x12: 26 pages for 12 classes. sed: 25 windows,
21 of them holding one page. Across the kit programs the metadata alone (bitmaps plus head) is 13 to 17 pages per
process, about 30% to 50% of each program's anonymous gap.

### M4. Speed on the same runs (`perf stat -r 3 -e instructions:u,page-faults`)

| Program | stock instr:u | libniji instr:u | ratio | stock faults | libniji faults |
|---|---|---|---|---|---|
| `ls -lR` (en_US) | 188.4M | 120.1M | 0.64 | 371 | 415 |
| `du -s` | 13.65M | 10.70M | 0.78 | 323 | 365 |
| `tar -cf /dev/null` | 56.2M | 53.1M | 0.94 | 141 | 178 |
| `sed -E s/([a-z]+)/x/` | 9624M | 6239M | 0.65 | 146 | 165 |
| `sort` (C) | 1566M | 1468M | 0.94 | 41361 | 41376 |

## 3. Findings

**F1. One root behind four gaps.** The slab (256 KiB, one class, one owner thread) decides four things at once:
where a block lives (each class gets its own pages), where its metadata lives (a fixed 2 KiB bitmap in a separate page
region), whether a block can grow (never past its class) and when memory returns (only as whole empty slabs, only at
`malloc_trim`). The measured gaps map onto these one to one: per-class pages (M2, M3), bitmap pages (M2), growth copies
(M1 grow, M2 du), resident memory after frees (M1 freeall), and address space per class (M1 spread 6 MiB against
0.46 MiB, issue #21's lineage). The size-class step above 1 KiB (M1 fill 2100: 1.23) is the fifth gap and is
independent. This is the premise's "one core, many entry points" shape, but only for footprint. Speed was designed
across the paths (one lookup for `free` and `realloc`, D-3.17 and D-3.18) and is ahead (M4).

**F2. HEAP-GROWTH-IN-PLACE is aimed at the wrong block size on the Zen 1 build host.** Its premise is large-block growth that copies.
Large blocks already grow by `remap` (heap.rs:2319), and M1's x1.5 and x2 chains to 8 MiB match stock within 1%. `du`'s
276 copy faults are inside slab windows: mid-size blocks moving class to class, each move landing on fresh pages in
another slab while the old block's pages stay resident. Three earlier stories each patched this with a heuristic:
REALLOC-FUSE's x2 forecast to 1 KiB (heap.rs:2260), HEAP-REUSE and REALLOC-GROW's x4 forecast from 2 KiB (2274), and
the matching keep-in-place slack (2283). They cut the moves (tar's directory reads: four moves to two, comment at heap.rs:2264-2271) but cannot remove them: grow +256 B
still moves 12 times against stock's 2. This is the libm pattern on a small scale: speed fixes layered on a constraint
nobody revisited. Not checked: the WL-KITS-RED-CAUSES suspicion that D-3.26's class change caused the 11-24 to 11-25
du step (no bisect was run here). Candidate G removes the mechanism whatever that bisect finds.

**F3. LS-HEAP-FOOTPRINT is part local, part inherent.** Of the +41 anonymous pages, 13 are metadata (local bitmaps 12,
head 1); candidate M removes most of them without touching the fast paths' shape. The rest is about 26 slab windows'
first and last pages plus rounding, which segregated storage pays by construction. The story's acceptance (row <= 1.10:
414 to <= 409 faults on the Zen 1 host) needs about 5 pages, so M alone should meet it. Its literal goal ("the +42 pages
removed") is not reachable without a non-segregated layout, which this report does not recommend.

**F4. Resident memory never shrinks without `malloc_trim`.** freeall 3000: 8.9 MiB stays resident against stock's
0.3 MiB. It does not show in the fault kits (short programs) but does in long-lived ones (shells, `make`, daemons). It
is a policy on `release_slab` (heap.rs:1178), not a structure change.

**F5. What is sound and should stay.** Out-of-band metadata and no per-block header (D-3.3, D-3.15): fill 16 uses
half stock's pages, and an overflow cannot reach allocator state. Per-thread slab caches with remote bitmaps (D-3.11,
D-3.16): the speed in M4 and the register. Sharded, lazily grown segments (D-3.22, D-3.24): address space already
bounded. Page-granular large blocks with `remap`: no copies above 64 KiB. `calloc`: neutral (M1).

## 4. Candidate designs

**G. A growth span for blocks that grow (closes F2; replaces three heuristics).** A small block that `realloc` grows
past `MID_FORECAST` (2 KiB) moves once into a growth span instead of the next forecast class. The span is a slab-sized
window (256 KiB of address space, taken like any slab) holding that one block at page granularity. Further growth up to
256 KiB is in place with no copy and no system call: the pages are already mapped and fault in when written. Past
256 KiB it becomes a large block by one `remap`. `free` finds the span as it finds a slab (the same offset arithmetic
with one block per slab), so the fast paths keep their shape. Bound: a few live spans per thread (8 proposed); past
that, today's forecast path. Expected effect, to be confirmed by the story: grow +256 B and x1.25 at stock's move
count; `du`'s `memmove` slab faults largely gone; `forecast_mid` and its keep-in-place slack retired. Costs:
256 KiB of address space per live growing block (bounded by the cap; it counts under `RLIMIT_AS`, D-3.14), and one
more slab kind in `locate`/`usable`. The x2 forecast below 1 KiB stays: those moves are cheap and cache-hot.

**M. Bitmaps sized by need, still out of band (closes most of F3's metadata part).** Keep the bitmap region but give
each slab only the bytes its class needs (blocks/8: 2 KiB for 16 B blocks, 32 B for 1 KiB blocks), packed from the
region's start as slabs are adopted, the offset kept in the unused head word 7 (heap.rs:176-183) and in the cache's
class record that the fast paths already load. The ~25 slabs of a kit program then share 1 to 3 bitmap pages instead
of 12 to 15. Remote bitmaps get the same packing. This is the step after D-3.15 (one record per slab to dense heads).
Fast-path cost: none expected (the bitmap address is already one load from the cache's class record); verify with
`cargo xtask bench --compare --counters` on cbench_malloc. An in-band alternative (the bitmap in the slab's first
bytes) saves the same pages but lets an overflow of one slab's last block reach the next slab's bitmap; not
recommended (F5).

**R. Automatic release of empty slabs (closes F4).** When a shard holds more empty slabs than a threshold
(proposed: 4, 1 MiB), `release_slab` discards the oldest one's pages (`Pages::discard`, as `trim` does), marked
`DISCARDED` so a later trim skips it. Cost: one `madvise` per slab beyond the threshold, on a path that runs only when
a whole slab empties. The threshold is the owner's call (D2).

**C. Size classes above 1 KiB (F1's fifth gap): measure first.** 8 per doubling from 1 to 4 KiB brings the class count
to exactly 64 (the masked-table cap, heap.rs:398) and halves the worst step (fill 2100: 2560 to 2304 bytes). But more
classes mean more slab windows per process (M3), the cost that F3 is about. Net effect unknown: a measure-first story
(kit faults with and without), no adoption on reasoning alone.

**Not recommended: variable slab sizes or a non-segregated layout.** Small first slabs would cut address space per
class (spread: 6 MiB) but break `free`'s offset lookup (one more load and a page map). Issue #21's bound is already met
(D-3.22, D-3.26). A mixed-size layout would remove the per-class page but rebuild the core that gives M4's speed. The
evidence does not justify either.

## 5. What this means for the queued stories

| Story | Verdict | Change |
|---|---|---|
| HEAP-GROWTH-IN-PLACE (62) | premise partly wrong on the Zen 1 build host (F2) | re-scope to candidate G. Keep its du acceptance; add the probe's grow +256 B and x1.25 rows (moves and faults vs stock) as acceptance |
| LS-HEAP-FOOTPRINT (56) | sound as a local story | build candidate M. Acceptance stays row <= 1.10; record that the residual about 28 pages are per-class pages (F3) |
| issue #21 address space | bounded (D-3.22, D-3.26) | no new work; G must respect `RLIMIT_AS` (D-3.14) |
| new: HEAP-RELEASE-EMPTY | F4 | candidate R, after the owner sets the threshold |
| new: HEAP-CLASSES-1K-4K | measure only | candidate C, a measurement with a decision rule ("adopt only if no kit row gets more faults") |

## 6. Decisions for the owner

1. **D1: re-scope HEAP-GROWTH-IN-PLACE to the growth span (G)?** Options: (a) re-scope to G; (b) keep the large-block
   scope (no effect on the Zen 1 host's du slab copies, F2); (c) lower `MAX_SMALL` so growing blocks become large sooner (one
   mapping per mid-size block: a system call pair per block, costly for many short-lived buffers). Recommendation: (a).
2. **D2: automatic return of empty slabs (R)?** Options: (a) a threshold of empty slabs per shard (4 / 1 MiB
   proposed); (b) a byte threshold matching a tunable; (c) keep trim-only (today). Recommendation: (a), with the
   threshold readable through the existing tunables mechanism, so that a long-running process's resident size falls
   back after a peak as stock's does (M1 freeall).
3. **D3: where bitmaps live (M)?** Options: (a) out of band, sized by need (M); (b) in band, in the slab's first bytes;
   (c) as now. Recommendation: (a): same pages saved as (b) without letting an overflow reach allocator metadata.
4. **D4: classes above 1 KiB (C)?** Options: (a) a measurement story first; (b) adopt 8 per doubling to 4 KiB now;
   (c) leave. Recommendation: (a).
5. **D5: the overall approach.** Options: (a) keep the slab core and add G, M and R as cross-cutting designs; (b) a
   redesign toward a non-segregated or variable-slab layout. Recommendation: (a): speed is ahead everywhere measured
   and the footprint gaps close with designs on the existing structure.

## 7. Limits of this report

* One host (the Zen 1 build host) and one tree. WL-KITS-RED-CAUSES G3 shows du's row depends on the host's tree, so the per-program
  page counts are that host's. The probe shapes (M1) do not depend on inputs.
* libniji was measured at 20ab6d4fb, not the base, using cached kits (heap difference stated in §2).
* The allocation trace (`validation/wl_alloctrace.sh`) chose the dynamic kit and recorded one call, so the per-call
  size histograms of du and tar were not taken. F2 rests on the fault addresses (M2) and the probe (M1), not on traced
  `realloc` chains.
* Candidate effects in §4 are expectations from the mechanism, not measurements; each story proves its own.
* Informational: decisions D-3.11 to D-3.16 are recorded in `plan/07-decisions/s04-byte-arrays-and-strings.md`, not in
  `s03-memory-allocation.md`.
