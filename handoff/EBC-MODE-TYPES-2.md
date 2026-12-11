# EBC-MODE-TYPES-2: thread mode carried by types through the mutex and stream locks

Branch `task/ebc-mode-types-2` (EBC-MODE-TYPES's branch plus this run; base `origin/next` 1ff4cfa16). Decision
D-22.38 (record updated, not the generated view). Read `handoff/EBC-MODE-TYPES.md` first for the module itself.

## What this run did

1. **No plain-boolean reader of the mode byte is left.** `niji_rt::thread::mode::alone()` and boundary
   `lock_alone()` are gone; the byte is read only by `mode::now()` / `with_mode!`.
2. **Mutex** (`crates/rt/src/pthread_sync.rs`): `lock_fast`, `unlock_fast`, `unlock_fast_deferred` and the new
   thin `lock_in` / `unlock_in` (over mode-free `lock_general` / `unlock_general`) take `P: mode::Source`, new in
   the mode module: `Live` reads the byte at the point of use, `Alone` / `Shared` are the mode itself. The exports
   and the general `lock` / `unlock` pass `Live`; `acquire_free` dispatches once into `acquire_free_in<M: Mode>`.
   `Ctx::alone` is gone. **Do not redo:** carrying `M: Mode` from the exports' entry (`with_mode!`) was tried
   (commit 6f3f17164) and measured worse: lock+unlock pair instructions normal 60.1 -> 64.1, normal_mt 60.2 ->
   63.2, recursive 77.1 -> 81.1, recursive_mt 77.2 -> 80.2 (the fast path's type/TID tests may leave first).
3. **Stream locks** (`crates/legacy/src/stdio_compat.rs`): `StreamLock::lock_in` / `unlock_in` take the mode
   (were `lock_alone(bool)` / `unlock_alone(bool)`); `with_list_inner` reads it once (`with_list_in<M>`);
   `Env::alone` is gone. `fclose` reads the mode for the take and again for the release (a cookie close may
   create a thread). The trait is imported as `ThreadMode` there (stdio has its own `Mode` struct).
4. **readdir** fast path (`crates/boundary/src/dirtree.rs`) matches `Now::Alone`.
5. **Tests** drive the plain forms with hidden `Alone::assume()` (rt `tests/pthread_sync.rs`: `lock_in(&T,
   Alone::assume(), ..)` vs `lock_in(&T, Shared, ..)`), the `Alloc::assume` pattern of ruling #10557: the
   `mode-reads` check counts `Alone::assume(` as a read in library sources (baseline 0 everywhere).
6. **Baseline** `xtask/src/mode_reads.tsv`: 26 reads in 7 files -> 17 in 4 (stdio 11, thread 4, dirtree 1, fork 1).
   Story ids replaced by D-22.38 in the comments this chain added (mode.rs, cap.rs, heap.rs, mode_reads.rs).

## Decisions in force / not changed on purpose

- Every remaining baselined read is boundary `alone()` = `owned() && __libc_single_threaded != 0` (or that
  load itself). It differs from the sticky byte: a fork child resets `__libc_single_threaded` to 1, the byte
  stays as the parent had it; a program can write `__libc_single_threaded`, not the byte. Ruling #10558: do not
  unify here; it goes with the stdio migration (the coordinator briefs it).
- No change of path in any process: the mutex, stream-lock and readdir sites read the same byte as before;
  `Env::alone`'s default (false) only applied to test `Env`s, which run Shared anyway.

## Migration list (remaining, in order)

1. **Unify the two representations with the stdio migration** (ruling #10558): decide the fork-child semantics
   (either the byte is set again in a fork child, since that child has one thread, or the stdio fast path is
   lost there), and whether a program's write to `__libc_single_threaded` still matters to libniji. Then move
   stdio's 11 `Locking` reads onto `M: Mode` (read once at each export, carried into `sc::` calls).
2. The rest of boundary `alone()`: `thread::serialized`, `thread::each_block`, `dirtree` lock-or-not (`m.lock`
   skipped alone), `fork`'s lock sweep (`let locks = !thread::alone()`), then `alone()` itself. `thread.rs`'s
   `SINGLE_THREADED.load` in `init_initial` is the seed of `mode::start` and stays.
3. `TryVec`/`TryBox` taking `Alloc<'_>`: its own story.

## Open questions / not done

- No test proves that a libniji-started process takes the plain mutex form (the change keeps the same byte, and
  the counts below show the same instructions); a lock-count assertion would catch a dispatch that always picks
  `Shared`. Left as INFORMATIONAL.
- Gate red on `niji::s16_nameservices_clauses s16_4_g_1` (wall-clock bound 0.9..2.5 s, got 3.59 s): see the
  report; not code this change reaches.
