# THREAD-MODE-UNIFY: one notion of "single-threaded"

Branch `task/thread-mode-unify` (from next c2f4fa143). Decision D-22.38 (record amended; the plan view is
train-owned and regenerates on landing).

## What changed

- All 17 plain reads (stdio 11, thread 4, dirtree 1, fork 1) match on `niji_rt::thread::mode::now()`. Boundary
  `thread::alone()` (`owned() && __libc_single_threaded`) is gone. `__libc_single_threaded` is still exported and kept
  as before (0 at the first thread creation, 1 in a fork child, left set by `clone` with `CLONE_VM`). The library no
  longer reads it, so a program writing it changes no lock.
- `mode::start()` takes no argument. The mode byte has three states (`UNSTARTED`, `ONE`, `LEFT`; still one byte, one
  start-up object, `now()` one compare), so start-up cannot turn the mode alone after a constructor created a thread (the case start-up's read of `__libc_single_threaded` covered). Unit test
  `start_after_a_thread_was_created_stays_shared`.
- `mode-reads` has no baseline (`xtask/src/mode_reads.tsv` deleted): any plain read or claim outside `mode.rs` is
  red. Unit test `a_read_or_a_claim_outside_the_module_is_red` replaces the baseline tests.

## Fork-child semantics (brief step 1, decided)

A fork child keeps its parent's mode, so the child of a threaded parent stays `Shared`. Facts:
- POSIX XSH `fork()`: the child of a multi-threaded process holds only the calling thread, with mutex states as they
  were, and may call only async-signal-safe functions until `exec`. None of the mode's adopters (stdio, heap, mutexes,
  `readdir`, `setlocale`, `fork`) is async-signal-safe. Plain forms there would only help programs that break that rule.
- The child behaves the same in either mode. `stdio::after_fork_in_child` (run for `fork` and `_Fork`) frees
  every stream lock a gone thread held, and `fork` sweeps the other library locks. So the choice is speed in
  POSIX-violating children against the `Alone` proofs (`release_mode`: no sleeper bit; the stdio skip: no other
  holder). Those proofs assume no other thread ever existed, and each would have to be redone for inherited lock words.
- Cost: the atomic forms, paid only in such a child.
Rejected alternative: going back to `Alone` after `fork()` only (its sweep resets the library's locks). It would be
faster in children that break the POSIX rule, but every `Alone` proof would need re-auditing for inherited state.

Named behaviour changes: after `clone(3)` with `CLONE_VM` (two tasks running), the stream locks, `fork`'s sweep,
the thread-list lock and dirtree's locks are taken where they were skipped (a race fixed). In a fork child of a
threaded parent they are taken in their atomic forms where they were skipped, with the same results. Test:
`conformance/c/s18_fork.c` `fork_child_uses_streams_a_gone_thread_held`. In a `_Fork` child of a threaded parent,
`__libc_single_threaded` is 1, and an unbuffered `fputc` on a stream whose lock another parent thread held succeeds;
`ftrylockfile` then finds the lock free. The wait for the child is a hang guard (up to 100000 polls, 1 ms apart).
The mode itself cannot be seen by a program in that child, so the `Shared` choice is proven by the record's reasoning
and the `mode-reads` check (no read of `__libc_single_threaded`), not by a behaviour test.

First plants run (superseded): my first test expected the child's `fputc` to wait for the held lock. That premise
was false (the child frees the lock), and the test's early return left the holder thread holding the lock, so
`exit`'s flush hung (baseline timeout 600 s).

## Not redone / open

- Holding `Alone` across a cookie function that creates a thread: not touched here. The skip semantics are as before.

## Jobs (shiki, role sh5)

See the report json (`handoff/reports/THREAD-MODE-UNIFY.json`) for labels and results.

## Exact next step

Land.
