# FAULT-COUNT-NOISE: page-fault probes count every fault, pinned, and refuse a major fault

Branch task/fault-count-noise (base origin/next e7228f225). Role shiki:~/w/sh5. Head: see the report json.

## Failure history (gate logs on mei, keke, shiki: every `FAIL` / `... FAILED` line of hot_text_products and heap_meta_products)

| log (host mei; keke and shiki have none) | test | readings | cause |
|---|---|---|---|
| ci-gate-6adbedc8c-1797090512 (train 1283), pass 2 | init_dynamic_startup_fault_count_does_not_depend_on_the_file_system | ext4 runs [53, 53, 52, 53, 53] (min 52), tmpfs [53 x5]; 52 != 53 | page-cache reclaim (below) |
| ci-gate-c0f98d898-1797065026 (12-12 09:05Z; most likely train 1271 or 1272) | init_data_clusters_hold_at_every_text_phase | forkmt child 8 > FORK_MT_BOUND 7 at all 6 pads; forkmt-parent runs spread [4,4,5,8,4], [8,4,4,4,8] | forkmt park race (fixed by FORKMT-PROBE-PARKED, landed 12-12 12:38Z, after this log) |
| ci-gate-ca24eacb1-1797066793 (12-12 09:35Z; the other of 1271/1272) | init_data_clusters_hold_at_every_text_phase | forkmt-parent at data 0x2000 [6 x5] > FORK_MT_PARENT_BOUND 4, other pads 4 with stray 6s | same |
| ebc-phase-attribute-2-faults-full2.log (developer log) | init_startup_state_follows_the_declared_order | developer run of an unlanded change | not noise evidence |

No heap_meta failure line exists in the logs left on the three hosts (the 4 that GATE-HALF-REPEATED-TESTS counted are
in logs no longer present, or counted differently); host load at those times is not recorded in the logs.

## Cause (train 1283)

`~/bin/gate` runs a gate in a cgroup with `MemoryMax=16G`, `MemorySwapMax=0` and private tmpfs `/tmp` and
`/dev/shm`. The tmpfs copies cannot be reclaimed (no swap); the build-tree copies (ext4) can, and a gate's builds
fill the cgroup's page cache. A reclaimed page of ld.so / libc.so.6 is read back by a **major** fault, which
`ru_minflt` does not count, so that run reads one fewer (52). The tmpfs side never moved; the low run was in the
middle of the series (not the first run), and the harness's minimum over runs then picked the low reading.
A reclaimed neighbour page can also add a fault (fault-around maps only cached pages), so the count can move up too.
Demonstrated with `posix_fadvise(DONTNEED)` (forced reclaim): see the repro rows in the hand-back. Plain load
(600 MB written + read in a 256 MB cgroup) gave 200 of 200 runs `faults 53 major 0` unpinned: the kernel keeps the
probe's hot files and reclaims the streamed pages, so the event needs a gate's mixed load and is rare.

## Change

* `crates/core/tests/oracle/fault_count.h`: the three probes report `faults <minor+major> major <major of the process
  and its waited-for children>`; one getrusage per sample (regen.sh's warm-up boundary unchanged).
* `crates/core/tests/support/fault_count.rs`: `parse` refuses a run with a major fault (its count is the page
  cache's); `pin` maps and mlocks the counted program's files (staged copy, locale archive, LD_LIBRARY_PATH objects)
  for the series, raising the soft RLIMIT_MEMLOCK to the hard one; a file that cannot be pinned gets a NOTE.
* hot_text `faults_env` and both heap_meta fault tests use them. Bounds, RUNS and the minimum are unchanged.
* New harness test `harness_fault_counts_refuse_a_major_fault_and_pinned_files_stay_cached` (skips, with the reason,
  where DONTNEED drops nothing).

## Open

* heap_meta's BOUND (3) and FIRST_BOUND (12) are measured + 1 by their own comments, so a one-fault plant passes them
  by design. RULING NEEDED whether to tighten them to the measured counts now that the counts are exact.
* The minimum over 5 runs stays. Every gate reading seen since FORKMT-PROBE-PARKED has had five equal runs, so
  "all runs equal" could replace it in a later story.
* The host C library's files (reference probes) are not pinned: they are charged to the root cgroup, not a gate's;
  a major fault there is refused by name, not counted.

## Next step

None in this story beyond landing; the plants file is handoff/FAULT-COUNT-NOISE-plants.txt.
