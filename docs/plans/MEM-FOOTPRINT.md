# MEM-FOOTPRINT: where libniji's extra resident memory comes from, and a ranked plan to reach glibc's footprint

Planning document (story MEM-FOOTPRINT-PLAN, issue libniji#42; no product code). Base: origin/next 284aa4aa6. All numbers are
from the Skylake-SP build host (Xeon Platinum 8151, Linux 6.8.0, Ubuntu glibc 2.39, transparent huge pages (THP) set to
`madvise`, khugepaged `max_ptes_none` 511, scan 4096 pages per 10 s). libniji programs run through the products' loader
(`ld-linux-x86-64.so.2 --library-path <products>`). glibc is observed black-box only: its syscalls, `/proc` and the
documented tunables. Probes and logs are in the story's handoff (`handoff/MEM-FOOTPRINT-PLAN.md`).

## 0. Answer in one paragraph

The issue reports two problems, and both are real. Their causes differ from the issue's guess. (1) The fixed ~2 MiB is
**not eager writing**. At the end of start libniji has written 10 pages (40 kB) of its first heap segment, the 4.3 MiB
anonymous mapping. Debian and Devuan ship THP `always`, so the first touch of a 2 MiB-aligned range inside that mapping
faults in one whole 2 MiB huge page, of which 504 pages are zero. With the heap THP-backed, `sleep` shows **2056 kB
private dirty in the 4.3 MiB mapping, the issue's exact number**. On a `madvise` host it shows 40 kB. glibc's start
heap is a small `brk` area that never contains a whole aligned 2 MiB range. (2) "Freed memory never goes back" is
**not true in general**. After a free-all burst libniji keeps *less* than glibc (9.7 vs 47 MiB of 64). It keeps more in
three specific places, all measured below: **khugepaged refilling** discarded or sparse ranges under THP `always`
(+73 MiB in 90 s on an idle 8-thread process, glibc flat); **exited threads' parked caches** (26 MiB after 8 threads
exit, glibc 1.3 MiB); and the **per-thread large-block keep** (D-3.13: up to 4 blocks / 64 MiB per thread, kept 100%
dirty). Huge pages are also worth a lot on big heaps (−36% cycles on a 512 MiB churn), so the fix is a density policy
for THP, not switching it off. Ranked plan in §3; item P1 ships first, on its own.

## 1. The start cost

### 1.1 Per mapping, at the first sleep syscall (`sleep 30`) or at `exit_group` (others)

`snap.py` stops the child with ptrace, then reads `/proc/<pid>/smaps`, `pagemap` and the page contents. "nz" counts
resident pages with non-zero content; "zero" counts resident all-zero pages. kB are private dirty unless noted.

| Program | glibc total | libniji total | libniji, THP-backed heap | of which the 4.3 MiB heap segment |
|---|---|---|---|---|
| `sleep 30` (en_US) | 112 (104) | 204 | 2220 anon | 40 (10 nz) / **2056 (10 nz, 504 zero)** |
| `sleep 30`, `LANG=C` | — | 176 | — | — |
| `true` | 92 | 148 | 148 | no heap |
| `hello` dynamic (one `printf`) | 112 | 184 | 2204 anon | 2056 THP-backed |
| `hello` static | 48 anon (712 incl. its data) | 52 anon (400 incl. its data) | — | — |

Without THP, libniji's start is ~60–90 kB over glibc and every page is accounted for. The owners come from `strace -k`
on libniji's own code:

| Mapping (libniji) | Size | Dirty kB | Owner | Eager? |
|---|---|---|---|---|
| first heap segment | 4420 KiB (`SEG_MIN` = 256 KiB metadata + 16 slabs) | 40: head page, 4 bitmap pages, 1 page in each of 5 slabs (5 classes) | `crates/rt/src/heap.rs` (first `malloc`) | no: touched by use |
| libc `.bss` | 640 KiB | 16–20 | loader, `map_planned` (libc.so.6's zero-fill) | by use |
| libc RELRO | 44 KiB | 44 | relocated read-only data | inherent (glibc 16) |
| TLS / thread block | 8 KiB | 4 | `ld::link::finish` | yes, small |
| main thread record | 68 KiB (`MAP_STACK`) | 4 | `thread::map_thread` from `runtime::start_under_niji_ld` | yes, small |
| loader `.bss` | 436 KiB | 12 | loader | by use |
| `[stack]` | 132 KiB | 32 (glibc 12) | start-up frames | by use |
| a 20 KiB area (`sleep` only) | 20 KiB | 12 | allocated after start (locale/stdio path) | by use |

**The 2 MiB is THP.** The heap reserves its first segment with `MAP_NORESERVE` and no THP advice
(`crates/boundary/src/heap.rs`, `map`/`map_room`/`grow`). Under `always`, the kernel backs the first fault in any
2 MiB-aligned range lying wholly inside the mapping with a huge page. A 4.3 MiB mapping always contains such a range,
and the slab pages touched at start fall in it. Nothing in libniji writes 2 MiB. The only advice the tree gives today is
`MADV_NOHUGEPAGE` on thread stacks (`crates/boundary/src/thread.rs`).

The same holds for every later segment: growth steps are `SEG_STEP` = 8 slabs (2 MiB). Any 2 MiB range with one
touched page becomes 2 MiB resident at fault time or, later, through khugepaged (§2.3). glibc's process heap is `brk`.
With its heap THP tunable on (`glibc.malloc.hugetlb=1`, which asks THP for its heap), `sleep` stays at 108 kB, because
a small `brk` area holds no aligned 2 MiB range.

## 2. The growth that stays

### 2.1 A burst, then free (main thread; 20000 blocks: 70% 16–256 B, 25% to 4 KiB, 4.8% to 64 KiB, 0.2% 128 KiB–1 MiB; each written)

| Shape | glibc after free | libniji after free | glibc after `malloc_trim` | libniji after `malloc_trim` |
|---|---|---|---|---|
| free all, 1 cycle (64 MiB peak) | 47372 kB | **9680** | 1700 | 6232 |
| free all, 5 cycles | 69032 | 10104 | — | — |
| keep every 32nd, 1 cycle | 47948 | 23580 | 5692 | 20148 |
| keep every 32nd, 5 cycles | 77612 | 48452 | — | — |
| free all, 680 MiB peak | 453772 | 13220 | 3108 | 9580 |
| same, THP-backed heaps | 58060 (hugetlb=1) | 14660 | 3292 | 11212 |

On the main thread libniji already returns most of a burst. Empty slabs past 4 per shard are discarded (D-3.33). glibc
keeps memory freed as small blocks until `malloc_trim` (16 B and 100 B shapes: 100% kept). It gives back freed runs of
1000 B blocks and larger even below a live top block (1% kept). The fragmented shape (one survivor per 32 blocks)
grows on both.

### 2.2 What glibc's `free` gives back, observed (single shapes, 8 MiB total)

* Blocks of 132 KiB and more come back at once (`munmap`). At 128 KiB and below they stay. The threshold observed at
  start lies between 131072 and 135168 bytes.
* After such a block is freed, glibc serves later blocks of that size from its heap. A hot 1 MiB `malloc`/`free` loop
  takes 572 faults over 200 000 rounds, without `mmap`/`munmap`. With the threshold pinned by the documented tunable
  (`glibc.malloc.mmap_threshold=131072`), every round maps and unmaps: 256 faults per round, **39.9 G cycles against
  0.62 G**. That is the cost of returning a hot block on every free.
* A thread's memory comes back when the thread frees it or exits: 47 MiB → 0.4 MiB at thread exit, and 0.4 MiB after
  free when the thread is already gone.

libniji, same shapes: large blocks are kept (1 MiB × 8: 4 kept, 50%; 4 MiB × 2 and 32 MiB × 1: **100% kept**). That
is D-3.13 (`LARGE_KEEP` 4, `LARGE_KEEP_BYTES` 64 MiB per thread, `crates/rt/src/heap.rs`). Slab classes keep 14–17%
(about 4 empty slabs, 1 MiB). The same hot 1 MiB loop costs libniji 328 faults and 0.64 G cycles, as glibc's default.

### 2.3 A GUI-shaped process (`gui.c`: per thread a long-lived set in ~25 classes, a 3000-block burst, 8 image-sized 1 MiB blocks; the burst is freed, the threads idle, then exit)

| kB private dirty | glibc | libniji | libniji, THP-backed heap | glibc hugetlb=1 |
|---|---|---|---|---|
| 1 thread: after free / after exit | 4688 / 264 | 9016 / 4156 | — | — |
| 8 threads: live peak | 103892 | 107024 | 123532 | 103876 |
| 8 threads: after free | 38100 | **65124** | 81616 | 38084 |
| 8 threads: idle 90 s later | — | — | **154520** (+73 MiB, flat after) | 38084 (flat) |
| 8 threads: after exit | 1272 | **26200** | 115784 | 1256 |
| 8 threads, 64 KiB "large": after free / after exit | 38548 / 1268 | 34408 / **28244** | — | — |

Three things libniji keeps that glibc does not:

* **K1, khugepaged refill (THP `always`).** With `max_ptes_none` 511, khugepaged collapses any 2 MiB range with one
  resident page into a full huge page. Slabs are per thread and per class, so they are sparse, and discarded empty
  slabs leave holes. The idle process grew from 81.6 to 154.5 MiB with no allocation at all. This matches the issue's
  "they keep what they grew to" (xfce4-panel 41.9 → 72.7 MiB while glibc stayed at 17.0).
* **K2, exited threads.** A thread's cache is parked at exit and keeps its slabs and large blocks resident: 26–28 MiB
  for 8 exited threads, about 3.3 MiB per thread, with or without large blocks. glibc returns its thread arenas.
* **K3, per-thread large keep.** 4 blocks / 64 MiB per thread, alive or parked, never aged: 8 threads × 4 × 1 MiB
  ≈ 27 MiB of the 65 − 38 MiB gap after free.

### 2.4 What huge pages are worth (cost side; `churn.c small`: random free + allocate in a live set, plus 4 random reads/writes per round; `perf stat -r 3`)

| Live set, 20 M rounds | libniji 4 KiB pages | libniji THP-backed | glibc | glibc hugetlb=1 |
|---|---|---|---|---|
| 512 MiB: user cycles | 76.4 G | **49.2 G (−36%)** | 75.2 G | 25.6 G (−66%) |
| 512 MiB: dTLB load misses | 297 M | 95 M | 279 M | 0.8 M |
| 64 MiB: user cycles | 28.3 G | 26.0 G (−8%) | 21.9 G | 12.1 G (−45%) |

Huge pages matter for big, dense heaps. Turning them off for the whole heap would trade the footprint for up to 36%
time on allocator-heavy large programs. The policy must keep them where a range is dense (§3, P4).

## 3. The plan, ranked by MiB saved against cost

Desktop estimates scale this host's measurements to the issue's table. The issue gives per-process figures only for a
few processes. The per-desktop estimate assumes ~50 libniji processes (Yohane to confirm with the count in §4.2). The
figures are expectations from the mechanism, labelled as such; each story proves its own.

| Rank | Item | Saves (measured here) | Expected on the desktop | Hot-path cost | Ships |
|---|---|---|---|---|---|
| **P1** | `MADV_NOHUGEPAGE` on the first segment's reservation (`SEG_MIN`) | 2016 kB per process at start (2056 → 40) | ~2 MiB × every process ≈ 100 MiB of the 461 MiB idle gap | one `madvise` at the first `malloc` (+1 syscall per process); no change to `malloc`/`free` | **first, alone** |
| **P2** | Park releases: at thread exit, hand the cache's empty slabs to the shard (D-3.33 then discards past 4) and drop its kept large blocks (all but the newest within a 2 MiB hand-over allowance, shared process-wide and aged by large operations, D-3.13) | 26 MiB of 26–28 MiB after 8 threads exit (3.3 MiB per thread) | GUI thread pools (GThreadPool, gio, dconf workers) come and go: several MiB per GUI process | thread exit only (one walk of the cache's partial lists); none on `malloc`/`free` | after P1, alone |
| **P3** | Large keep: a process-wide bound and aging, returned with `MADV_DONTNEED` | 27 MiB of the 8-thread gap after free; 100% kept blocks above the bound | panel/desktop pixbufs and surfaces (1–32 MiB): most of the per-process growth that is not THP | free path +1 compare against the existing process-wide `large_kept` counter; aging = a counter per cache read on the large path only; return = 1 `madvise` per dropped block | after P2 (same file) |
| **P4** | Density-based THP for later segments: map with `MADV_NOHUGEPAGE`; when a 2 MiB-aligned group of 8 slabs is in use and dense, clear it with `MADV_HUGEPAGE`; when a slab in a promoted group is discarded, demote the group first | K1: the +73 MiB idle refill; keeps the −36% cycles of §2.4 on dense heaps | the "keeps what it grew to" growth of long-running processes (issue: +31 MiB xfce4-panel, +15 MiB xfdesktop) | one `madvise` per segment growth step and per promotion/demotion (slab adoption and release paths, never per block) | last; needs P1's `Pages` method |

Details per item:

* **P1.** Files: `crates/boundary/src/heap.rs` (a `Pages::no_huge(addr, len)` method calling the existing
  `raw::madvise`) and `crates/rt/src/heap.rs` (call it on the first reservation and on each `grow`). Writer area: heap
  (one writer: the parked HEAP-START-FOOTPRINT-2 branch touches the same files, so sequence P1 after it or park it for
  good). Tests: extend `crates/rt/tests/heap_and_sync.rs` with "a new segment carries `nh` in its smaps VmFlags", which
  holds on any host whatever its THP setting. Add the start ratchet row of §4.1. Plants: drop the call (VmFlags test
  red); apply it to the wrong range (the ratchet red). Decision record: D-3.<next> ("small-block segments are not
  THP-eligible until P4 promotes them"). Not a difference from glibc (no interface changes). Its large-heap cost is
  nil until a heap outgrows its first 4.25 MiB, which is why P1 can ship before P4.
* **P2.** Files: `crates/rt/src/heap.rs` (`park_cache`, `hand_over` at park, `heap/large.rs`). Tests: `gui`-shaped test in
  `heap_and_sync.rs` (threads exit, the parked cache holds no empty slab and no large block). Plants: skip the release
  (test red). Counts: thread create/exit bench rows (instructions per pair) before/after.
* **P3.** (In: D-3.13 as amended; the large keeper is `crates/rt/src/heap/large.rs`.) Bound: return kept large blocks past `max(16 MiB, 4 MiB × live threads)` process-wide. Aging: a block not
  reused within the next 64 large-block operations of its cache is dropped at the next large operation. glibc's
  observed behaviour is close: blocks of one hot size are served without syscalls, and everything comes back when idle
  or at thread exit. Return with `MADV_DONTNEED` (or `munmap`, as D-3.13 does today). **Not `MADV_FREE`**: its pages
  stay counted in RSS and private dirty until memory pressure, so users and Yohane's table would see no change. The
  §2.2 row prices the trade: dropping a hot 1 MiB block on every free costs 256 faults and ~200 k cycles per reuse, so
  the bound and the aging must spare a hot loop. The acceptance row is the hot 1 MiB loop: ≤ 1.02× its instructions
  and faults today. Tunable: `niji.malloc.keep_large_bytes`, beside D-3.33's tunable. D-3.13 amended (owner's ruling
  on the bound, recommend the one above).
* **P4.** Files: both heap files. A promoted group is noted in the segment head (one bit per group). The promotion test
  runs when a slab is adopted: all 8 slabs of the group owned and their touched frontiers (`R_BITS` bits 40..64, D-3.31)
  ≥ 50%. Demotion runs in `discard_past`/`trim` before the discard, so khugepaged never refills a hole. Measured
  acceptance: §2.3's idle-90 s row flat (no growth after free), and §2.4's 512 MiB churn within 5% of the THP-backed
  cycles. Owner ruling needed on the density threshold (recommend: 8 of 8 slabs owned, frontier ≥ 50%).

Which ship alone: P1 (largest per-process win, smallest change, no hot path) first; then P2 and P3, each local to the
heap and independently measurable. Same writer area means one after the other. P4 last, on P1's method. The parked
HEAP-START-FOOTPRINT-2 (start faults, not footprint) does not block any of these. Its packing area touches pages inside
the first segment, so rebase it after P1 or keep it parked.

### 3.1 With P1–P3 in: where a GTK-like start's private dirty goes (input to P4 and any P5)

`gtk-query-settings` with no display (it loads libgtk-3 and the GLib, Pango, cairo and X stacks, ~70 objects, runs
GTK's initialisation until the display check, then exits), stopped at `exit_group` by `snap.py`. Owners by `strace -k`
on libniji's own code (`owners.sh`). glibc 1320 kB, libniji 2144 kB (1.62×, the issue's "GTK clients ~1.5×"). The
objects' own data and RELRO pages are the same on both systems.

| Rank | Item (libniji) | libniji kB | glibc kB | Owner |
|---|---|---|---|---|
| 1 | Loader per-object records: two page-sized mappings per loaded object (138 maps of 0.9–4 KiB), merged into one 560 KiB area | 552 | inside its 144 kB `[heap]` | `ld::image::image_view`, `image_spans` (from `ld::dlopen::start_object` and `ld::link`) |
| 2 | First heap segment (GLib type system, GTK init) | 224 | 144 `[heap]`, loader records included | `heap` first reservation |
| 3 | Loader's dlopen area (496 KiB) | 68 | — | `ld::dlopen::loader` |
| 4 | `[stack]` at exit | 64 (8 zero pages) | 12 | start-up and loader frames |
| 5 | Loader `.bss` (440 KiB) | 52 | — | loader |
| 6 | libc `.bss` (640 KiB) | 32 | — | libc |
| 7 | libc RELRO and data | 40 | 24 | relocated data |
| — | Other small anonymous areas (thread record, TLS, memo table, locale) | ~136 | ~168 | |

Kept large blocks hold nothing here: this start frees no large block. Item 1 alone is two thirds of the gap: packing the
loader's per-object records into one arena (about 0.9 KiB each) would save about 400 kB per GTK process, more than any
heap item left. Heap work (P4) matters for long-lived, growing processes (§2.3), not this start.

## 4. Measurement method for the code stories

### 4.1 CI ratchet rows (fail when a bare program's start dirties more than a bound)

* **Row R1, THP eligibility (host-independent).** A test starts a dynamic and a static bare program that call
  `malloc(1)` and stop at exit. It asserts that every anonymous mapping libniji's heap created carries `nh` in
  `VmFlags` (until P4, or "not promoted" after it). CI hosts run THP `madvise`, so a dirty-page bound alone would never
  see the 2 MiB. This row does, on any host.
* **Row R2, dirty bound.** The same programs, stopped at `exit_group` by ptrace (as `snap.py` does). The process's
  `Anonymous` memory (`/proc/<pid>/smaps_rollup`: heap, stack and copied writable data; not `Private_Dirty`, which also
  counts the program's own file pages while they are dirty in the page cache, on a tmpfs target or before writeback)
  must stay ≤ a recorded bound: 48-52 kB measured for the static bare start (bound 64 kB). The dynamic figures in
  this plan, 148 kB for `true` and 184 kB for `hello`, were measured as `Private_Dirty` and are re-measured as
  `Anonymous` when their tests are written. Bound = the measured value rounded up to the next 16 kB; lowered only,
  never raised without a ruling. Deterministic: page counts, no time. Name the spec clause as `no spec
  clause` (footprint).
* **Row R3, return after free.** `burst.c` and `gui.c` shapes as tests on page counts: after free ≤ the bound recorded
  per shape, after thread exit ≤ 2 MiB above the start.

### 4.2 For each code story and for Yohane

* Before/after on the same products for §1.1 (`snap.py`), §2.3 (`gui 8` with a 90 s idle, the THP-backed variant until
  a THP `always` host is in the lab), §2.4 (`churn small 512`, `perf stat -r 3`: instructions, cycles, dTLB misses) and
  the hot large loop (`churn large 1024`).
* Yohane's desktop: per process `Private_Dirty`, **`AnonHugePages`** (from `/proc/<pid>/smaps_rollup`) and the count of
  libniji processes, idle and after closing Firefox and Thunderbird. P1 shows as `AnonHugePages` falling by 2048 kB
  per process. P2 and P3 show as panel and desktop private dirty returning to idle after the windows close. P4 shows
  as no growth across an idle hour.

## 5. Limits

* Measured on a THP `madvise` host. THP `always` is emulated by advising the heap's mappings only (scratch build, never
  committed), so other mappings THP `always` would also affect (large blocks, `.bss`) are not covered. A THP `always`
  lab host or VM would close this.
* The desktop shares in §3 are estimates. Only Yohane's `AnonHugePages` and per-process figures can split the issue's
  461 MiB between THP and the kept memory.
* Not covered: memory outside the C library (GTK caches, fontconfig) is the same on both systems by construction.
