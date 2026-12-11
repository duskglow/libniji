# EBC-MODE-TYPES: thread mode and the right to allocate carried by types

Id: EBC-MODE-TYPES
Kind: code
Priority: 80
Size: L
Host: -
Model: opus
Effort: high
BUDGET: 180 tool calls / 350k
Premise: EFFICIENT-BY-CONSTRUCTION pillar 6 (design analysis section 8). Each lock site asks the thread mode itself: 31 `alone()`/`LOCK_ALONE` sites in 5 boundary files. `rt` cannot ask at all, because the mode lives in boundary (thread.rs:304). So the large-block heap path takes 4 locked operations per 256 KiB malloc/free pair with one thread, where the reference takes none (PERF-PATTERN-AUDIT inventory #14). Allocation-free contexts are policed by a lint (`fork-child-alloc`), not by the compiler.

## The change
1. **Mode primitive in rt.** Move the single-thread state and its reader into `rt::thread::mode`. Add zero-sized `Alone` and `Shared` types implementing `Mode`: `M::Lock` guards, and `M::atomic` read-modify-write helpers that are plain loads and stores under `Alone`.
2. **First adopter: HEAP-LARGE-MODE.** The large-block path takes `M: Mode`; malloc/free read the mode once at the entry. Coordinate so HEAP-LARGE-MODE's fix lands as this adoption, not as a local check.
3. **Allocation capability.** `Alloc<'_>`, a token that allocating constructors in rt and core take (`TryVec`, `TryBox`, heap entries). Async-signal-safe entries, the fork child and the loader before relocation never hold one. Its constructor is `unsafe` in boundary, under the unsafe audit. Migrate the constructors and their callers in the files this story touches. Baseline the rest.

## Enforcement (acceptance criterion: show that the wrong way fails to compile or fails precheck)
- Reading the mode byte or `LOCK_ALONE` outside `rt::thread::mode` fails precheck (PRECHECK-WASTE-CHECKS lint family; baseline 31 rows). Plant it.
- A lock taken without a `Mode` fails to compile.
- An async-signal-safe entry calling an allocating helper fails to compile. Show both errors on a scratch copy.

## Acceptance
- Inventory #14: 0 locked operations per 256 KiB pair with one thread. Instruction counts cannot see a locked operation (inventory root cause 5), so count the locked operations and book timing (`ops timing-book`, §5) for the malloc rows.
- No `bench/instr_limits.tsv` row slower. Multi-threaded rows (cbench_thread) no slower in time.
- Fork-child behaviour unchanged (the fork tests in the direct tier).

**JOBS:** gate, plants, counts, timing.
