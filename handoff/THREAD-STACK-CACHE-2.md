# THREAD-STACK-CACHE-2 (re-scoped: the heap's large block across thread exit)

The story id names the old, false premise (a new stack mapped per thread; stacks were already cached,
challenge #13399). Branch `task/thread-stack-cache-2`, head: see `reports/THREAD-STACK-CACHE-2.json`.
Stacks on `task/thread-stack-cache` (sync with `--base origin/task/thread-stack-cache`).

## Done (run 1)

* Review CR-THREAD-STACK-CACHE-R1, blocking 1, by the coordinator's direction: the previous run's
  "a parked warm head keeps its large blocks" is reverted (`heap.rs` back to base there; `chill` and the
  `parked_holding` exception are gone). New: one process-wide hand-over pool (`heap/large.rs`:
  `hand_over`, `handover_push`, `handover_take`, `reuse_handover`, `age_handover`, `shed_handover`):
  at park the newest kept blocks, at most 4 (`HANDOVER_SLOTS`) and 2 MiB (`HANDOVER_LARGE_BYTES`,
  tunable `niji.malloc.handover_large_bytes`), go to the pool, the rest are unmapped; any large
  allocation takes a serving block from the pool first; pool bytes count in `large_kept` (the
  #13044 bound); a cache over the bound sheds the pool before its own; pool blocks age by
  process-wide large operations (`handover_clock`, ticked only while the pool is non-empty) and go
  after `LARGE_AGE`; `malloc_trim` empties it. Fast paths pay one relaxed load of `handover_bytes`.
* Blocking 2: D-3.13, D-3.33, docs/plans/MEM-FOOTPRINT.md P2 updated (base churn numbers in D-3.13;
  HEAD churn numbers still to add, see next step).
* Tunable wired: `crates/core/src/config.rs` (+ unit test), start-up reader `crates/boundary/src/heap.rs`,
  `ld.so --list-tunables` (`report.rs` + `ldso_program_options.rs`), `docs/tunables.md`, release note.
* Tests: (a) `heap_and_sync.rs` `a_live_thread_keeps_reusing_its_large_block_after_workers_exit`
  (review scenario, default and 16 MiB allowance, no map in 200 iterations); (b) footprint test
  back to 0 exited-thread large bytes once aged (2 blocks = 2 MiB before aging); (c)
  `heap_threads.rs` `an_exited_threads_large_block_serves_the_next_thread`. Plants: 4 in
  `THREAD-STACK-CACHE-2-plants.txt`.

## Exact next step (refresh leg)

1. Read `~/logs/thread-stack-cache-2-gate.log` and `thread-stack-cache-2-plants.log` on mei; fix any red.
2. Churn numbers on HEAD vs base da2466f37 vs glibc (mei; strace -f -c + perf stat, 1000 create+join
   pairs, cbench thread_churn body; the previous run's probe is the cbench body): kernel/user instr,
   faults, mmap/munmap per 1000 pairs; add them to D-3.13 (replace "base: ..." with base/head/glibc).
   Expect mmap+munmap per 1000 pairs ~8 as in run 1's (parked-keep) head.
3. Coordinator item 3 (#13402), NOT started: MADV_DONTNEED of a cached stack's used pages (below the
   guard and TLS) when it goes into the stack cache (`crates/rt/src/thread.rs` `release_mapping`),
   one call per exit; re-measure the 64-thread burst private dirty (run 1: libniji +988 kB, glibc
   +92 kB) and churn; churn > 2% slower: report it rather than keep it. Add a plant.
4. Gate + plants on the final head, handback-check. Run 1: plants-1 4 of 4 CAUGHT on a28e0923f (code unchanged by the clippy fix after it); gate-1 RED on clippy collapsible_if only (fixed in the next commit, gate not rerun). Plants dir was /dev/shm; mei roles live on /mnt/zram (Skylake-SP rule): use /mnt/zram next time.

## Do not redo

Stack caching (exists, D-22.9); the parked-keep design (reverted on review); stack cache tunable
(#13403, not needed).
