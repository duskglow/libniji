# HEAP-LARGE-MODE: the heap's large-block path takes the thread mode as a value and pays no locked operation with one thread

Id: HEAP-LARGE-MODE
Kind: code
Priority: 56
Size: M
Host: -
Model: opus
Effort: high
BUDGET: 130 tool calls / 200k
Premise: PERF-PATTERN-AUDIT (keke, Zen 1, next 9b818d928): malloc(256 KiB) + free, single-threaded, costs glibc 363 instructions and 0 locked operations per pair, libniji 418 instructions and 4 locked operations (AMD Retired Lock Instructions, event 0x25 unit masks 0x04 + 0x08, calibrated on a row of exactly one locked add: 0.91 + 0.09). Sites: crates/rt/src/heap.rs:1903 (`large.lock`), 1908-1913 (`large_used`, `large_count`, `large_mapped` fetch_add), 1970-1974 (free: lock, fetch_sub x2), 1947/1963/2012 (`large_kept`). Cause: `alone()`/`lock_alone()` live in boundary (thread.rs:304, 311) and rt cannot ask; the 64-byte path pays none (0 locked, 112 vs 140 instructions). Instruction counts cannot show this: a locked operation is one instruction of about 20 cycles.

Pillar 6 (mode and capability as types): the heap receives the thread mode as a value from its caller (or a type
parameter), so the single-thread path follows from the type. No new `if alone()` check inside rt. Blocked on
EFFICIENT-BY-CONSTRUCTION's pillar-6 design; the coordinator sets `Stacks-on:`.

## The change

1. The large path's lock and statistics counters take the mode: with one thread, plain loads and stores (the
   MUTEX-2 rule: the mode is cleared for good before a thread exists; a cookie or callback that can create a thread
   is never called under these locks, so one read of the mode per call suffices; check that this holds).
2. Count before and after: instructions and locked operations per malloc/free pair at 256 KiB, 1 MiB and realloc
   growth past the large threshold; then time the 256 KiB row on a booked timing host (§5: a latency-bound change,
   instructions mislead).

## Decision rule and bar

- Done when the large pair pays 0 locked operations with one thread and its instructions are no worse; keep the change
  only if the timed row is not slower.
- Behaviour identical; multi-threaded heap stress tests unchanged (repeat 20); plants: a plant that skips the atomic
  form after a thread exists must be caught.
- No start-up count and no bench row worse (malloc rows, both libraries).

**JOBS:** gate, plants, counts, percall.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
