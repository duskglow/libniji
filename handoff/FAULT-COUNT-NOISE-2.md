# FAULT-COUNT-NOISE-2: fault series pin what the warm-up maps and drop a run with a major fault

Branch task/fault-count-noise-2 (on task/fault-count-noise, base origin/next e7228f225). Role mei:~/w/s3. Head: see
handoff/reports/FAULT-COUNT-NOISE-2.json. Earlier record: handoff/FAULT-COUNT-NOISE.md (cause analysis of train 1283).

## Done (review CR-FAULT-COUNT-NOISE-R1 blocking item; rulings #11877, #11879)

* `fault_count::series(runs, roots, before, run)` (crates/core/tests/support/fault_count.rs) is the one path every fault
  test takes (hot_text `faults_env`, both heap_meta tests): a warm-up run with `NIJI_MAPS=1`, whose probe copies
  `/proc/self/maps` to stderr after its count (`fault_count_maps`, raw system calls); the harness pins each mapped
  range (mmap + mlock of that range only, review note 4), a bind-mounted file (the probe archive in the namespace)
  found by inode under `roots`, a `(deleted)` file the run made itself skipped, plus `/etc/ld.so.cache` whole (the
  host loader maps and unmaps it before `main`, seen with strace on mei, so no maps list it). The reference probes
  and the host-locale fallback are covered by construction (blocking item).
* Only the warm-up asks for the maps: the environment check is inline with immediate compares, so counted runs and
  the build-time start-up trace run no new code or data. The first attempt (dump in every run) broke
  STARTUP-TEXT-WINDOWS and WINDOW-BIN-BYTES in `cargo xtask so` (the trace runs to exit); this one holds them.
  Consequence: counted runs list no maps, so there is no per-run "mapped only pinned files" check; the drop rule
  below catches an unpinned file that loses pages.
* Ruling #11877: a run with a major fault is not a sample: dropped (NOTE with its count and major count), whatever it
  counted; after RUNS drops the series fails (persistent cause). Dropped runs seen: 0 in the 57 hot_text + heap_meta
  tests on mei (job fault-count-noise-2-after2) and in the gate (see report).
* Counts: every hot_text COUNT row and heap_meta (2, 5) equal on mei between the inherited head 5c1f47d88
  (job fault-count-noise-2-before) and this change (after2): the probe change moves no count.
* Review notes fixed: stale "minor faults" comments (page_faults.c fork/forkmt), include order and double blank lines,
  story id in fault_count.h's comment (now D-X.49), measure.py refuses a run with a major fault. Note 1: the drop
  message asserts no cause. Old handoff scripts that parse `minflt` (handoff/LAYOUT-TOOL-BOUND-SHARED-tools/pf.py,
  handoff/FORKMT-PROBE-PARKED-loaded.sh) read nothing now: do not rerun them expecting numbers.
* Harness test renamed `harness_fault_counts_pin_what_the_warm_up_mapped_and_drop_a_major_fault`: parse of a report
  with maps, the drop rule, a pinned range surviving DONTNEED, a probe run from an evicted file reporting a major
  fault, and the dynamic reference run from the build tree with its own file, every pinned file and the loader cache
  evicted before each counted run (stays green; brief item 1).
* Plants: handoff/FAULT-COUNT-NOISE-2-plants.txt (8: pin derivation, loader cache, mlock, drop rule, major report,
  maps request, inode lookup in roots, deleted-file skip; consumers covered). The previous run's plants file was
  removed (its patterns and test name no longer exist).
* Start-up plant (ruling #11879): handoff/FAULT-COUNT-NOISE-2-startup-plant.txt, on mei with NIJI_FAULT_BOUNDS=enforce.
  As inherited (a store to a static nobody reads) it SURVIVED with the dynamic counts unchanged (52 / 74 / 79, every
  run equal): the write added no fault (store removed, or a page start-up writes anyway), so it showed nothing. With a
  page of its own (page-aligned array, written through black_box) `cargo xtask so` stops at STARTUP-DATA-DECLARED
  (start-up data outside the declared set) before any fault-count test runs: the per-story layout gate catches it.
  So "the counted runs move by exactly +1" was not shown: the build refuses the products first.
* Plants run 1 (job fault-count-noise-2-plants, older head): 2 survived and were fixed. transient-unpinned: any program
  start on the host reads /etc/ld.so.cache back right after an eviction, so the test now checks the pin itself.
  roots-ignored: mode true maps no locale archive, so the plant runs the static short programs (mode locale).

## Open / not here

* Over-bound static start-up ratio (mei too: 358 of 345) and an exact start-up row: STARTUP-FAULT-ROWS-EXACT.
* heap_meta BOUND/FIRST_BOUND tightening: HEAP-META-BOUNDS-EXACT (FIRST_BOUND 12 vs 5 measured on mei, BOUND 3 vs 2).
* A file mapped and unmapped mid-run by a future probe mode (other than the loader cache) is not pinned; it would
  show as dropped runs, then a failure after RUNS drops.

## Next step

Land after the gate and plants named in the report are green.
