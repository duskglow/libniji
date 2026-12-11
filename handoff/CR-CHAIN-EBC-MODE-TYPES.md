# CR-CHAIN-EBC-MODE-TYPES: whole-chain code review of EBC-MODE-TYPES (leg 1 first reviewed here)

Branch `task/cr-chain-ebc-mode-types` (handoff only; no code changed). Reviewed diff:
`origin/next...origin/task/ebc-mode-types-4` (head 4731beab3, code head e1e62e4d3), 37 files, +1468/-364.
The record is `handoff/reports/CR-CHAIN-EBC-MODE-TYPES.review.json`. `ops code-review record CR-CHAIN-EBC-MODE-TYPES`
answered "no code review CR-CHAIN-EBC-MODE-TYPES": the dispatcher has no review entry under this id, so it is not
recorded there.

## Verdict: CHANGES (1 blocking, 4 notes)

Checked and sound (do not redo):
- The plain forms are reachable only with an `Alone`. Every plain form in the heap large path (`map/reuse/drop/unmap/
  free/remap_large`, `note_peaks`) goes through `M::add/sub/or/and/max` or `mode::Lock` -> `RawMutex::*_mode`. `Mode`
  is sealed and `ALONE` is a const (const-asserted). `Alone` has a private field and is made only by `now()` or by
  `assume`, which mode-reads confines (R2/R3).
- The `with_mode!` scopes (`alloc_slow` x2, `alloc_secure`, `free_slow` Large, `resize_slow` remap only, `trim`) call
  no program code: `resize`'s `copy` closure is outside the scope, and `Pages` and `cache()` create no thread.
  `park_cache` and `stats` use `Shared`.
- Fork: `lock_all`/`unlock_all` take the large lock with `Shared`. A child keeps the byte, so a Shared parent gives a
  Shared child, which is conservative. `fork`'s own lock decision reads `__libc_single_threaded`, not the byte (unchanged).
- Thread creation: every library clone that shares memory either calls `leave()` before the system call
  (`create_inner`, `clone(3)` without `CLONE_VFORK`) or suspends the caller (`spawn_clone_vm`, VM|VFORK).
  `remap_large` behaves the same as the inline code it replaced.

## Draft brief for the next leg (EBC-MODE-TYPES-6, or folded into -5 before it enters CI)

Blocking 1 (readability, the doc states a safety invariant that does not hold): `crates/rt/src/cap.rs` lines 5-10 say
"a function without a token cannot allocate from the heap, and the compiler says so. Contexts that must never allocate
hold none: the async-signal-safe entries, a fork child ..., the loader ...". In boundary, where those contexts live,
this is false. `pub static CTX` (boundary `heap.rs:380`) carries the token in a `pub` field (legacy
`malloc_compat.rs:32`). `fork.rs:79`, `aio.rs:433`, `timer.rs:512`, `mqueue.rs:127`, `stacks.rs:109` and
`pthread.rs:54` allocate through it. `heap::CTX.alloc` copies a token out without alloc-grant seeing it, and
`rust_alloc` and the global allocator need none. The same overclaim is in boundary `heap.rs:387` ("Not exported from
the module ... never with a token of its own") and in D-22.38 ("so a function without one cannot allocate from the
heap").
Fix: make the three texts say what holds: the compiler guarantee covers rt, core and legacy code not handed an
`Alloc` or a `Ctx`; boundary code reaches the allocator through `CTX`, `rust_alloc` and the global allocator.
Text-only change. No plants are needed (no code changes); run `cargo xtask static` (records) and precheck.

Optional in the same leg (the notes): drop the unused `Alloc::lend`; one idiom for `too_many_arguments` (`map_large`'s
tuple parameter vs `resize_held`'s allow); story ids out of the new comments (thread.rs:248, startup-state.list,
D-22.38); state in D-22.38 the assumption that every task sharing memory is created through the library's paths (a
raw `syscall(SYS_clone*, CLONE_VM)` bypasses `leave()`).

## Follow-up rows (not this leg)
- Make the allocation token non-ambient in boundary (CTX not a pub static with a pub token): needed before
  cap.rs's original claim can be true.
- HEAP-LARGE-MODE: add a regression guard for the 0-locked-ops claim (no Rust test runs the Alone instantiation; a
  mutant that always picks Shared survives every test), and a libc.so .text size row for the duplicated large path.
- Probe whether `syscall()` should clear the thread mode for `clone`/`clone3` with `CLONE_VM`.
