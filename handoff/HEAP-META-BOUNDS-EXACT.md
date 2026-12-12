# HEAP-META-BOUNDS-EXACT: heap_meta's fault bounds at the measured counts

Branch task/heap-meta-bounds-exact, stacked on task/fault-count-noise-3 (911089dac; not on next yet). Role mei:~/w/s2.
Code head ec1857679 (gate and plants ran there); later commits touch handoff/ only.

## Done

* BOUND 3 -> 2, FIRST_BOUND 12 -> 5 (`crates/products/tests/image/heap_meta_products.rs`); comments say exact.
* Premise: BOUND was count + 1 (2 measured). FIRST_BOUND was count + 7, not + 1: the first malloc(16) now takes 5
  faults, not the 11 the old comment listed (flagged #12018).
* The first-malloc probe's per-run count was not one value: 5 or 6 (6 in 21/200 mei, 11/200 keke, 24/200 shiki,
  no major fault; the series minimum read 5 in 40/40 on mei, but 5 runs all at 6 is about 1e-5 per test run, a
  rare flake at an exact bound). Cause: the randomized layout. With `setarch -R`, 200 of 200 read 5. The initial
  stack sits at a random offset in its page, so the path's frames reached a new stack page in some runs only.
  Fix (coordinator ruling on #12018: fix the measurement): `FAULT_COUNT_FIX_STACK()` in
  `crates/core/tests/oracle/fault_count.h` moves the stack pointer to one offset in its page (alloca) before
  the first count; heap_first_faults.c uses it. heap_meta_faults.c needs none: its warm-up malloc already touched
  those stack pages (2 in 600 of 600 runs).

## Results (job logs under ~/logs on each host; scripts ~/work/HEAP-META-BOUNDS-EXACT/{measure,aslr}.sh)

200 counted runs per probe per host after one warm-up, under load (1 GiB memory cgroup, 600 MB page-cache
streamer on disk, 4 busy loops), probes run from disk (fault-around as in the test), same static binaries on all hosts.

| job | heap_meta | heap_first |
|---|---|---|
| mei heap-meta-bounds-exact-counts-mei (before the fix) | 200 at 2 | 179 at 5, 21 at 6 |
| keke heap-meta-bounds-exact-counts-keke (before) | 199 at 2, +1 major-fault run at 2 | 188 at 5, 11 at 6, +1 major at 5 |
| shiki heap-meta-bounds-exact-counts-shiki (before) | 200 at 2 | 176 at 5, 24 at 6 |
| mei heap-meta-bounds-exact-aslr-mei (no load) | 200 at 2 (aslr), 199 at 2 + 1 major (fixed) | aslr 174 at 5, 25 at 6, +1 major; fixed 200 at 5 |
| mei heap-meta-bounds-exact-counts2-mei (fixed stack) | 200 at 2 | 199 at 5, +1 major at 5 |
| keke heap-meta-bounds-exact-counts2-keke (fixed stack) | 198 at 2, +2 major at 2 | 200 at 5 |
| shiki heap-meta-bounds-exact-counts2-shiki (fixed stack) | 200 at 2 | 200 at 5 |

Series (the asserted value, 40 test runs each under the same load, mei, counts2): heap_meta 40/40 at 2, heap_first
40/40 at 5. shiki ran cleanly despite the reported storage pressure (rc 0, 0 failures).

* Gate `heap-meta-bounds-exact-gate` (mei): affected ok, direct tier, 32 targets.
* Plants `heap-meta-bounds-exact-plants` (mei): 2 of 2 CAUGHT (handoff/HEAP-META-BOUNDS-EXACT-plants.txt): a
  fresh page touched inside each probe's counted window fails with exactly `3 page faults > 2` and `6 page faults > 5`.
  The stack fix has no plant: without it the test fails about once in 1e5 runs, which no plant can show; the
  per-host runs above are its evidence.

## Open / not here

* page_faults.c (start-up probes) may share the stack-offset spread (FAULT-COUNT-NOISE-3 saw the reference at
  49 in 197 and 50 in 3 runs, no major fault); `FAULT_COUNT_FIX_STACK` is there for it. Not measured here.

## Next step

Land after FAULT-COUNT-NOISE-3 (this branch stacks on it).
