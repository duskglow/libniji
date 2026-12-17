# THREAD-STACK-CACHE (re-scoped: the heap's large block across thread exit)

**Superseded by [THREAD-STACK-CACHE-2.md](THREAD-STACK-CACHE-2.md).** This page records the first run only. Its
parked-keep design (`keep_parked_large`, `chill`, below) was reverted after review; exited threads' large blocks now
go through one process-wide hand-over pool (D-3.13). Cached stacks now give their pages back, which reverses the
"no change" section below (D-22.9).

The story id names the brief's original premise (a new stack mapped per thread), which was false: thread stacks
were already cached and reused (`thread.rs` `take_mapping`/`release_mapping`, 40 MiB, D-22.9). Challenge #13399,
accepted by the coordinator; the story was re-scoped to the real cause in the heap.

Branch `task/thread-stack-cache`. Head: see the report JSON.

## Evidence for the re-scope (mei, base da2466f37, 1000 create+join pairs, strace -f -c and perf stat)

| run | mmap | munmap | madvise | kernel instr/pair | user instr/pair | faults/pair |
|---|---|---|---|---|---|---|
| libniji, empty thread body | 3 | 2 | 1 | 70.9k | 1.30k | 0.03 |
| glibc, empty thread body | 9 | 1 | 1000 | 79.0k | 2.40k | 0.065 |
| libniji, cbench thread_churn body | 1008 | 1004 | 5 | 98.0k | 14.06k | 1.09 |
| glibc, cbench thread_churn body | 11 | 4 | 1000 | 79.3k | 16.02k | 0.075 |

`strace -f` of the body run: every per-thread call is `mmap(NULL, 1048576)` / `munmap(.., 1048576)`, the thread's
1 MiB `malloc` block. Parking a thread's cache dropped every kept large block, and the next thread, which takes over
the same parked cache (D-3.11), mapped a new one.

## The change

`Heap::park_cache`: a parking cache keeps its large blocks while it is its pool's warm head, within the process-wide
large bound (`keep_parked_large`: oldest dropped while `large_kept > large_bound`, after the bound is lowered for the
exiting thread). A displaced warm head and `malloc_trim` cool a parked cache through one function, `chill` (empty
slabs and large blocks), so no cold parked cache keeps a large block. The self-test check `parked_holding` allows a
kept large block only in a pool's warm head.

## Stack cache MADV_DONTNEED: measured, no change (coordinator note item 2)

Probe (64 threads each touching 200 KiB of stack, then joined, idle): private dirty after the burst libniji +988 kB,
glibc +92 kB. The extra is the stack cache's touched pages: at most 40 MiB of stacks are cached (4 default 8 MiB
stacks), and dirty is bounded by that. Releasing them (one madvise per thread exit, as the reference does) would
add a syscall per create+exit and refaults of the stack's top pages to every thread churn, where libniji is now
ahead (70.9k vs 79.0k kernel, 0.03 vs 0.065 faults per pair). Decision rule: change only if the memory gain comes
with no slower measured churn row. Not shown to pay; left as is. A cheap middle way for a later story: discard only
the part of a cached stack below its top pages, or only when the cache holds more than one stack.

## Open / next

* Head numbers (mei, per pair, cbench body): kernel instr 93.8k -> 70.0k (glibc 79.0k), user 14.04k -> 13.81k (glibc 16.02k), faults 1.057 -> 0.059 (glibc 0.075), mmap+munmap per 1000 pairs 2012 -> 8 (glibc 15). Gate4 and plants4 green on fd591328a (2 of 2 caught).
* Not done: a stack cache tunable (`glibc.pthread.stack_cache_size`); the brief's stack items were dropped by the
  coordinator's note.
