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
Shown by the new harness test (a probe exec'd from a file whose pages DONTNEED dropped reports major faults and is
refused; a pinned file keeps all 64 pages through the same DONTNEED), green on shiki in gate2. Not reproduced as a
loaded flake: shiki (~/work/FAULT-COUNT-NOISE/exp/exp.sh: the dynamic probe staged on the zram ext4 tree, run in
`gate 1G`/`gate 256M` with a page-cache streamer of 600 MB written and re-read): repro3 200 of 200 runs
`faults 53 major 0` unpinned and pinned; repro5 (products rebuilt, DONTNEED before each run, files not synced) 200 of
200 `faults 52 major 0` both ways (DONTNEED cannot drop dirty pages). The kernel keeps the probe's hot files and
reclaims the streamed pages, so the event needs a gate's mixed load; 1 low run in the history of 3 hosts.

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
* The minimum over 5 runs stays (not changed here; not measured whether all five runs now always agree, which
  would let "all runs equal" replace it).
* The host C library's files (reference probes) are not pinned: they are charged to the root cgroup, not a gate's;
  a major fault there is refused by name, not counted.

* Start-up plant (one more .bss page written by __libc_start_main, in the plants file, commented out): not run. On
  shiki no fault-count test can fail on one fault: fault bounds only report unless NIJI_FAULT_BOUNDS=enforce
  (D-X.136); with enforce, the static startup-only ratio is already over its bound there (358 of 345, the reference
  reads 28; 39 earlier shiki gate logs show it), and the dynamic one has 20% headroom (52 against 48, 1084 of 1355).
  Run it on a ratio host (mei, Skylake-SP) with the command in the plants file.

## Next step

Land after plants5 (3 harness plants). Then the start-up plant on mei with NIJI_FAULT_BOUNDS=enforce (above).
