# HEAP-LARGE-MODE: the heap's large path takes the thread mode as a value (verification and guards)

Branch `task/heap-large-mode`, stacked on `task/ebc-mode-types-4` (4731beab3, not on next; base of the stack
`origin/next` 1ff4cfa16). Decision D-22.38 (EBC-MODE-TYPES). Read `handoff/EBC-MODE-TYPES.md` first.

## What this run is (coordinator #10853)

The brief's code change (the large path's lock and counters take `M: Mode`) was already on the stacked parent
EBC-MODE-TYPES. The coordinator confirmed: no new heap code; do the parent's open items, plus (later note) a regression
guard for the 0-locked claim and a `.text` size row. This run adds tests only.

## Done

1. **MUTEX-2 audit of the large path.** Under `Alone` (read once by `with_mode!` in `alloc_slow`, `alloc_secure`,
   `free_slow`, `resize_slow`, `trim`), the path calls only heap-internal code and `Pages` (`KernelPages`: mmap,
   munmap, mremap, madvise, wipe); `free_large`'s `self.cache()` may make the first cache (`unpark`/`new_cache`, heap
   locks and mappings only). No program callback, cookie or hook runs between the read and the last use, so no thread
   can appear there. The mode is cleared before the clone in `pthread_create` (thread.rs) and in `clone(3)` with
   `CLONE_VM` without `CLONE_VFORK` (fork.rs). A signal handler that re-enters malloc while the plain lock is held
   waits for good, as it does with the atomic form (malloc is not async-signal-safe). Not covered, and not this
   story's: a program that makes a `CLONE_VM` task with a raw `syscall(SYS_clone, ...)` bypasses `leave()`; this is
   the same for every MUTEX-2 path.
2. **Test `a_large_block_waits_for_the_large_lock_another_thread_holds`** (heap_meta_products.rs, oracle
   `heap_large_lock_wait.c`): thread T holds the large lock inside realloc's `mremap`, which a seccomp user
   notification on T stops. Main asks for a large block and must block in futex (`/proc/self/task/<tid>/syscall`).
   The supervisor then lets the mremap run, and the release must wake main. Deterministic, with no timing window;
   hang guard of 20000 x 1 ms steps; skips with the reason if the filter or the /proc file is unavailable.
3. **Test `a_large_pair_alone_takes_no_locked_instruction`** (oracle `heap_large_locked.c`; coordinator note on
   review CR-CHAIN-EBC-MODE-TYPES): retired locked instructions per 256 KiB / 1 MiB pair in a static libniji process,
   using the Intel 0xd0/0x21 or AMD 0x25/0x0f event. It is calibrated on one `lock add` per step (0.8..1.2), with a
   bound < 0.5 per pair. An unknown vendor, a refused counter or a failed calibration skips with the reason. It ran
   (not skipped) in the final gate on the Haswell-EP role.

## Measurements (shiki, Haswell-EP; job `heap-large-mode-counts-2`; locked = lock_loads 0x21d0; per pair, 3 runs)

| row | glibc lock/instr | before (1ff4cfa16) | after (this head) |
|---|---|---|---|
| malloc+free 256 KiB | 0 / 365 | 4 / 418 | **0 / 418** |
| malloc+free 1 MiB | 0 / 365 | 4 / 439 | **0 / 439** |
| malloc 192 KiB, realloc 2 MiB, free | 0 / 516 | 21 / 1140-1176 | **0 / 1123-1141** |
| malloc+free 64 B (control) | 0 / 144 | 0 / 120 | 0 / 120 |
| 256 KiB, one idle thread exists | 4 / 390 | 4 / 418 | 4 / **426** |
| 1 MiB, one idle thread exists | 4 / 390 | 4 / 439 | 4 / **447** |
| realloc 2 MiB, one idle thread | 6 / 549 | 21 / 1140-1158 | 21 / 1174-1188 |

- **Shared-mode cost (finding):** with a thread, the large pair is 8 instructions slower than before (+1.9%); the
  realloc row is about +30. The single-thread rows are unchanged or better. This comes from the parent's per-mode
  instantiation (see RULING in the report); this run did not change heap code.
- `libc.so.6` `.text`: 3919881 -> 3949257 bytes (+29376, +0.75%), base 1ff4cfa16 vs this head. That is the whole
  EBC-MODE-TYPES stack, not only the duplicated large path; the per-function split was not measured.
- Timing: not re-run. This head's library code is the parent's, timed on kotori (`ebc-mode-types-timing-1`, Ivy
  Bridge): 256 KiB 125.0 -> 103.5 ns, 1 MiB 130.4 -> 106.6 ns (glibc 72.9 / 72.2).
- Bench rows (`cargo xtask bench --compare --counters cbench_malloc cbench_startup`, before vs after) are in job `heap-large-mode-counts-2`, which was still running at hand-back (the before half had finished). They were not read in this run: the dispatcher checks the rc, and the per-row comparison is open.

## Jobs (shiki, role sh3)

- `heap-large-mode-gate-2` (final head): direct tier, 11 of 11 passed, 0 skipped.
- `heap-large-mode-plants-2` (head 72a247e98): 4 of 4 CAUGHT (results in the plants file), rc 0.
- `heap-large-mode-counts-2` (final head): the tables above.
- `heap-large-mode-repeat20` (head bd78123d2; later commits add tests and the plants file only):
  `affected --run --repeat 20 --only heap_threads,heap_and_sync,heap_meta_products`: 20 of 20 ok.
- Superseded: `heap-large-mode-gate` (head bd78123d2, green, before the second test), `heap-large-mode-plants`
  (baseline timed out: the commands ran `cargo xtask so` themselves although the tool rebuilds the products),
  `heap-large-mode-counts` (script called git in the synced, non-git tree), `heap-large-mode-try1` (first test run).

## Exact next step

Land with the parent chain. A follow-up for the shared-mode +8 instructions per large pair is in the report's
rulings: decide whether to look into it.
