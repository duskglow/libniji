# HEAP-META-BOUNDS-EXACT: heap_meta's fault bounds at the measured counts

Branch task/heap-meta-bounds-exact-2 (continues task/heap-meta-bounds-exact; its base FAULT-COUNT-NOISE-3 is on
next now). Role mei:~/w/s1. Code head 761c3acd8 (gate and plants ran on that code); later commits touch handoff/
only.

## Run 2 (HEAP-META-BOUNDS-EXACT-2)

* CI red of run 1 (train dc8f637eb, merged with next): heap_meta read 3 > 2. Cause, measured on current next
  (job heap-meta-bounds-exact-2-m1-next, 60/60 runs at 3; perf page-fault samples with addresses): the counted
  window held one heap bitmap page, the probe's own `sizes` rodata page and a text page of `free` (first called in
  the window). Next's text layout had moved free off a page the warm-up had mapped. With free warmed: 2. So both
  heap probes counted the program's own pages, and any layout change could move them. Neither count was a heap
  regression.
* Fix (shared, in the probe primitive): `fault_count_populate()` in `crates/core/tests/oracle/fault_count.h` maps
  the program's loaded segments (from `__ehdr_start`'s program headers; writable pages written with their own
  value, RELRO only read) and 128 KiB of stack below the caller, before the count. It replaces
  `FAULT_COUNT_FIX_STACK` (run 1): a fixed in-page offset did not fix whether start-up had already touched the page
  below (perf showed a stack fault in the first malloc under another environment). Both heap probes call it first.
* Bounds: BOUND 2 -> 1 (the one new bitmap page), FIRST_BOUND 5 -> 4 (the heap's own 4 pages: 2 in first_cache, 2
  in refill, per perf).

## Results (logs ~/logs/<label>.log on each host; scripts ~/work/HEAP-META-BOUNDS-EXACT-2/)

| job | products | heap_meta | heap_first |
|---|---|---|---|
| mei heap-meta-bounds-exact-2-m1-next (old probe) | next | 60 at 3 (free warmed: 60 at 2) | - |
| mei heap-meta-bounds-exact-2-m3-next (populate; env empty, 15 KB, job; 200 each) | next | 599 at 1, +1 major at 1 | 599 at 4, +1 major at 4 |
| mei heap-meta-bounds-exact-2-m3-branch (same) | branch (other layout) | 599 at 1, +1 major at 1 | 600 at 4 |
| keke heap-meta-bounds-exact-2-load-keke (load: 1 GiB cgroup, streamer, 4 busy loops; 200) | branch | 198 at 1, +2 major at 1 | 200 at 4 |
| mei heap-meta-bounds-exact-2-load-mei (same load, + 40 series per test) | branch | 200 at 1; series 40/40 at 1 | 200 at 4; series 40/40 at 4 |

* Gate heap-meta-bounds-exact-2-gate (mei): affected ok, direct, 32 targets, 1005 passed. Precheck GREEN.
* Plants (handoff/HEAP-META-BOUNDS-EXACT-2-plants.txt): a fresh heap block touched in each window caught (count over
  1, over 4); populate skipping read-only segments caught (heap_meta over 1). The write-back of writable pages
  survived (plants-1): neither probe today writes a data/bss page start-up left clean; kept as a guard against
  a layout where one does, declared `equivalent:` (plants-2).
* shiki not measured (ruling #12018: mei + keke enough while shiki is under I/O pressure).

## Open / not here

* page_faults.c (start-up probes) counts text and data faults on purpose; `fault_count_populate` is not for it.

## Next step

Land (train). Nothing left on this chain.
