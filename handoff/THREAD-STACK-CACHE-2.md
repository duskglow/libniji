# THREAD-STACK-CACHE-2 (re-scoped: the heap's large block across thread exit, and cached stacks' pages)

The story id names the old, false premise (a new stack mapped per thread; stacks were already cached,
challenge #13399). Branch `task/thread-stack-cache-2`, head: see `reports/THREAD-STACK-CACHE-2.json`.
Stacks on `task/thread-stack-cache` (sync with `--base origin/task/thread-stack-cache`).

## Done

* Leg 1 (review CR-THREAD-STACK-CACHE-R1, coordinator's direction): one process-wide hand-over pool for an
  exiting thread's large blocks (`heap/large.rs`; 4 slots, 2 MiB, tunable `niji.malloc.handover_large_bytes`,
  inside the #13044 bound, shed first, aged by LARGE_AGE, emptied by `malloc_trim`); records D-3.13, D-3.33,
  MEM-FOOTPRINT P2; tests (a)(b)(c) and 4 plants.
* Leg 2: gate2 red was the release note's missing front matter only (fixed). Churn numbers in D-3.13
  (mei, 1000 create+join pairs, cbench body, per pair): base 1008 mmap/1004 munmap in all, 92.1k kernel +
  14.0k user instr, 1.06 faults; head 6 mmap/2 munmap, 67.3k + 14.0k, 0.06 faults; glibc 11 mmap/4 munmap/
  1000 madvise, 76.6k + 16.0k, 0.08 faults.
* Coordinator item 3 (#13402), stack pages: `crates/boundary/src/thread.rs` `drop_stack_pages`, one
  `madvise(MADV_DONTNEED)` from the guard top to one page (`STACK_KEEP`) below the stack top, called when a
  mapping joins a NON-EMPTY cache (join path and detached sweep). Measured variants (mei, kernel instr per
  1000 pairs / faults / madvise; 64-thread burst, 64 KiB stack each, private dirty delta):
  no release 67.1M / 59 / 5, +220 kB; release at every exit keeping the top page 73.9M (+12% kernel, +10%
  total: over the 2% limit) / 59 / 1002, +28 kB; release at every exit, whole stack ~79M / 1058 / 1002,
  +16 kB; chosen (non-empty cache only) 67.3M / 59 / 2, +28 kB; glibc 76.6M / 76 / 1000, +92 kB.
  Recorded in D-22.9. Test: `conformance/c/s22_lifecycle.c` `cached_stack_check` (mincore: a joined
  thread's deep stack page is not resident; the next thread on the mapping starts with fresh TLS).
  Plant `stack-pages-kept`.
* Probes and scripts: mei `~/work/THREAD-STACK-CACHE-2/` (churn.c, burst.c, counts.sh, variants.sh).

## Open

* One unexplained row: the counts4 job's head burst row read +220 kB (3 runs); the same binary then read
  +28 kB in 20 of 20 runs (burstrep job), 3 of 3 in another job and over ssh. Not reproduced since.
* The first cached mapping keeps its dirty stack (one stack's worth after a burst) by design.

* Gate5 green (17 suites, 10992 tests, 116 conformance) and plants4 5/5 CAUGHT, both on 8da756795.
  Gate3 had failed: the test's `mincore` is outside the systemd-system-service sandbox profile's system
  call filter (SIGSYS); the check now uses `madvise(MADV_NORMAL)` and reads the page.

## Exact next step

None in this story: hand back (review).

## Do not redo

Stack caching (exists, D-22.9); the parked-keep design (reverted on review); stack cache tunable (#13403);
the release-at-every-exit variant (measured, over the 2% churn limit).
