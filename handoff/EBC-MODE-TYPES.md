# EBC-MODE-TYPES: thread mode and the right to allocate carried by types

Branch `task/ebc-mode-types` (from `origin/next` 1ff4cfa16). Decision D-22.38.

## What landed on the branch

1. **`niji_rt::thread::mode`** (`crates/rt/src/thread/mode.rs`) owns the private sticky single-thread byte
   (MUTEX-2; was `niji_boundary::thread::LOCK_ALONE`): `start(single)` at `init_initial`, `leave()` before a thread
   or a `CLONE_VM` task. `now()` yields `Alone` (zero-sized, private field: only `now()` makes one) or `Shared`.
   `Mode` (sealed): `add/sub/or/and/max` on `AtomicUsize/U64/U32`, plain loads and stores under `Alone`;
   `mode::Lock` (wraps `RawMutex`) is taken only through a `Mode` (`lock(m, sys)`, `lock_raw(m, sys)`).
   `with_mode!(m => body)` reads the mode once and compiles the body per mode. A const assertion pins
   `Shared` to the atomic form.
2. **First adopter, the heap large path** (`crates/rt/src/heap.rs`): `map_large`, `reuse_large`, `drop_large`,
   `unmap_large`, `free_large`, `note_peaks`, new `remap_large` take `M: Mode`; the mode is read once where the
   large path starts (`alloc_slow`, `alloc_secure`, `free_slow`, `resize_slow`, `trim`); `park_cache` and `stats`
   take `Shared` (an exiting thread is never alone; stats is rare). HEAP-LARGE-MODE's fix is this adoption.
3. **`niji_rt::cap::Alloc<'_>`** (`crates/rt/src/cap.rs`): zero-sized token taken by every heap entry that hands
   out or moves a block (`alloc`, `alloc_fast`, `alloc_group`, `alloc_slow`, `alloc_secure`, `resize`,
   `resize_held`); the legacy allocation context (`malloc_compat::Ctx`) carries one. Minted only in
   `crates/boundary/src/heap.rs` (`const A`, plus `thread_atexit_block()` for process.rs).
4. **Enforcement.** Static checks `mode-reads` (plain reads of the mode outside the module, per-file ratchet
   baseline `xtask/src/mode_reads.tsv`, 26 reads in 7 files; was 31 sites with `LOCK_ALONE`) and `alloc-grant`
   (`Alloc::assume` only in boundary heap.rs), both in `cargo xtask static` (so in precheck) and in
   `XTASK_AUDITS`. Compile errors shown on a scratch copy (job `ebc-mode-types-demo-1`, shiki):
   - lock without a Mode (`self.large.lock(sys)`): `E0277 the trait bound &S: mode::Mode is not satisfied` +
     `E0061 this method takes 2 arguments but 1 argument was supplied`;
   - fork child `child_reset` calling `HEAP.alloc_slow(&CSys, &KernelPages, 64, 16)`: `E0061 this method takes 5
     arguments but 4 arguments were supplied` (+ E0277 on the shifted argument).

## Decisions in force / not changed on purpose

- Boundary `alone()` still reads `__libc_single_threaded` (reset to 1 in a fork child; the sticky byte is not):
  unifying them changes the fork-child-of-a-threaded-parent stdio fast path and the program-writable semantics.
  Baselined, not migrated (26 rows: stdio 14, thread 5, dirtree 2, rt pthread_sync `Ctx::alone` 2, sync, fork,
  legacy stdio_compat 1 each).
- `Alloc::assume` is a hidden safe `const fn` confined by `alloc-grant`, not an `unsafe fn`: rt/core forbid
  `unsafe` and the unsafe audit has no category for it (RULING NEEDED in the hand-back).
- `TryVec`/`TryBox` (1299 uses in 98 files) still allocate through the global allocator without a token; boundary's
  own helpers (`rust_alloc`, `caller_alloc`, `CTX`) are callable from any boundary code. The compile-time guarantee
  covers rt, core and legacy code that is not handed a token or the context.

## Measurements

Probe: malloc/free pairs in a loop, counted around the loop only (user space), the difference of a 3000- and a
1000-pair run. Locked operations = `mem_uops_retired.lock_loads` (Haswell raw 0x21d0). Counts job
`ebc-mode-types-counts-3` (shiki, Haswell-EP), libniji before = origin/next 1ff4cfa16, after = this branch:

| row | glibc lock / instr | before lock / instr | after lock / instr |
|---|---|---|---|
| malloc+free 256 KiB | 0 / 365 | 4 / 418 | **0** / 418 |
| malloc+free 1 MiB | 0 / 365 | 4 / 439 | **0** / 439 |
| malloc 192 KiB, realloc 2 MiB, free | 0 / 516 | 21 / 1158 | **0** / 1136.5 |
| malloc+free 64 B (control) | 0 / 144 | 0 / 120 | 0 / 120 |

Timing job `kotori:ebc-mode-types-timing-1` (Ivy Bridge, booked), ns per pair, best of 7x20000 per run, min over 5
interleaved rounds: 256 KiB 72.9 / 125.0 / **103.5**; 1 MiB 72.2 / 130.4 / **106.6**; realloc 2 MiB 114 / 21555 /
21841 (medians 22151 -> 22050: the mremap system call and faults dominate, noise); 64 B 25.9 / 30.4 / 27.1 (medians
30.4 / 30.5). The remaining large-pair gap to glibc (instructions 418 vs 365, time 103 vs 73 ns) is not lock cost.
The realloc-growth row is ~190x glibc's time: a large-block growth path finding, not this story's.

## Next steps

- Migrate the baselined mode reads (stdio's `Locking` path first: 14 rows) onto `M: Mode`, lowering the baseline.
- `TryVec`/`TryBox` constructors taking `Alloc<'_>`: its own story (98 files); baseline by the `alloc-grant` family.
