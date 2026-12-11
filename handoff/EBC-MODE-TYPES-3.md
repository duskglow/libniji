# EBC-MODE-TYPES-3: RawMutex's plain lock forms take the mode as a type

Branch `task/ebc-mode-types-3` (EBC-MODE-TYPES-2's branch plus this run; base `origin/next` 1ff4cfa16). Decision
D-22.38 (record updated). Read `handoff/EBC-MODE-TYPES.md` and `handoff/EBC-MODE-TYPES-2.md` first.

## What this run did (review CR-EBC-MODE-TYPES-2-R1, both blocking findings)

1. **Blocking 1.** `RawMutex::{try_lock_alone, lock_raw_alone, release_alone, unlock_alone}(alone: bool, ..)` are
   now `try_lock_mode`, `lock_raw_mode`, `release_mode`, `unlock_mode`, generic over `M: Mode` and taking the
   mode value (`crates/rt/src/sync.rs`). The plain form now needs an `Alone`, which library code gets only from
   `now()`. All six callers pass their `m`: `mode::Lock::{lock, lock_raw, unlock}` and its guard's drop (the
   guard's field is `m` now), `StreamLock::lock_in`/`unlock_in` and `with_list_in` (`crates/legacy/src/stdio_compat.rs`).
   The generated paths are unchanged: `M::ALONE` is the constant the bool used to carry.
2. **Making it impossible to add back.** `mode-reads` (`xtask/src/mode_reads.rs`) also counts a `bool`
   parameter, field or binding named for the mode (`alone`, `single_thread`, `one_thread`, `multi_thread`,
   `single`, `threaded`, by substring or exact name), with baseline 0 (no hits in the library sources).
   Unit test `finds_the_mode_carried_as_a_bool`.
3. **Blocking 2.** The `mode.rs` module doc and the D-22.38 body now say: in library code only `now()` makes an
   `Alone` (`mode-reads` rejects `Alone::assume()` there), so holding one is the proof; tests may assume one.
   They also say no lock primitive takes the mode as a `bool`. Story ids removed from the module doc's title.

## Decisions in force / not changed on purpose

- Kept `StreamLock::lock_in`'s `M::ALONE &&` guard: under `Shared` it goes straight to `lock`, as before.
- Not done (non-blocking review notes, out of scope per the coordinator: "Nothing else in scope"): a test or
  plant for `Live::get`'s dispatch to Alone; `Alone::assume` being caught by token text only (an alias
  `use ..::Alone as A; A::assume()` is missed, same as alloc-grant); the `Mutex::lock_in` vs
  `RawMutex::lock_in` naming; story ids in the dirtree and pthread_sync comments.
- The name rule is a heuristic: a mode bool under another name (`plain: bool`) is not caught. The type is the
  main guard: any plain take through these methods needs an `Alone`.

## Migration list (remaining, unchanged from EBC-MODE-TYPES-2)

1. Unify boundary `alone()` (`__libc_single_threaded`) with the sticky byte, with the stdio migration (ruling #10558).
2. The rest of boundary `alone()`: `thread::serialized`, `thread::each_block`, dirtree's `lock_unless_alone`,
   `fork`'s lock sweep, then `alone()` itself.
3. `TryVec`/`TryBox` taking `Alloc<'_>`: its own story.

## Jobs (shiki, role sh3)

- `ebc-mode-types-3-gate` (code head 84f4a1913; later commits touch handoff/ only): rc 1, one failure, all
  other steps ok: `niji-boundary::appendix_a_primitives k_requeue` (left 0, right 1 at line 1734). Its
  `parked_waiter` sleeps 100 ms and assumes the waiter is then in `FUTEX_WAIT`. Under gate load it may not be,
  so `FUTEX_REQUEUE` moves 0. It calls the kernel futex directly and this change does not reach it.
  `ebc-mode-types-3-krequeue-repeat` (`--repeat 20 --only appendix_a_primitives`): 20 of 20 pass. Flagged
  #10770; not fixed because the coordinator scoped this run to the review items. Fix: retry the requeue until it
  moves one waiter, as `k_wait_bitset` does for its wake.
- `ebc-mode-types-3-plants-2`: 2 CAUGHT of 2 (`handoff/EBC-MODE-TYPES-3-plants.txt`). The first plants job was
  stopped: its `bool-lock-back` mutant did not compile.
- `ebc-mode-types-3-counts` (`bench --counters-only --only cbench_hot,cbench_stdio`) against EBC-MODE-TYPES-2's
  `counts-after2`: niji instructions per call unchanged. Mutex lock+unlock pairs normal / normal_mt / recursive /
  recursive_mt are 60.0 / 60.2 / 77.1 / 77.2 (were 60.1 / 60.2 / 77.1 / 77.2). Stream locks: stdio putc 23.2,
  fputs_32 125.0, getc 21.4 (all as before). Every other row is within 0.03%.

## Exact next step

Land (review round 2). Then the coordinator briefs item 1 of the migration list.
