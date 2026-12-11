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

- `ebc-mode-types-3-gate` (code head 84f4a1913) was red on one test only:
  `niji-boundary::appendix_a_primitives k_requeue` (requeue moved 0 waiters, expected 1). The test helper
  `parked_waiter` slept 100 ms and assumed the waiter was then in `FUTEX_WAIT`. Under gate load it may not be.
  The test calls the kernel futex directly and the mode change does not reach it.
  `ebc-mode-types-3-krequeue-repeat`: 20 of 20 pass on their own. **Fixed at the shared helper** (commits
  852681a30, 0e0c115a8): the waiter publishes its tid, and `parked_waiter` returns once
  `/proc/self/task/<tid>/syscall` names the futex call (proc(5): shown only while blocked in it). The poll has a
  1000-step budget as a hang guard, inside the waiter's 5 s timeout. A vanished file (the waiter left) ends it
  with the guard's message. This fixes `k_requeue` and `k_cmp_requeue`. Flagged #10770 and #10775. The owner's
  rule (fix what the direct gate finds) and the ban on reruns-to-pass left no other way to a green gate. Plant
  `futex-park-unseen` (in plants-3 it found the vanishing-file case, fixed in 0e0c115a8).
- Final jobs on 0e0c115a8: `ebc-mode-types-3-gate-3`, `ebc-mode-types-3-plants-4` (3 plants). Earlier runs are
  listed as SUPERSEDED in the report.
- `ebc-mode-types-3-counts` (head 364cf189f; only a boundary test file changed since) (`bench --counters-only --only cbench_hot,cbench_stdio`) against EBC-MODE-TYPES-2's
  `counts-after2`: niji instructions per call unchanged. Mutex lock+unlock pairs normal / normal_mt / recursive /
  recursive_mt are 60.0 / 60.2 / 77.1 / 77.2 (were 60.1 / 60.2 / 77.1 / 77.2). Stream locks: stdio putc 23.2,
  fputs_32 125.0, getc 21.4 (all as before). Every other row is within 0.03%.

## Exact next step

Land (review round 2). Then the coordinator briefs item 1 of the migration list.
