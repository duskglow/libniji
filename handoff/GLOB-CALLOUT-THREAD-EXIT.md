# GLOB-CALLOUT-THREAD-EXIT

Branch `task/glob-callout-thread-exit`, base `origin/next` (207202317).

## What changed (D-14.26)

- `glob`'s five call-out types (`abi::callback::Glob*Fn`) are plain `extern "C"`, as D-14.6's other callbacks
  are: `glob`'s Rust frames have no landing pads, so `pthread_exit`, cancellation or a C++ throw in a call-out
  unwinds through them (buffers-only exit or forced unwind).
- `niji::pattern::glob::KernelAccess` keeps its one open `DirStream` in a caller-owned slot (`held`);
  `close_held` closes it. With an `errfunc`, the boundary runs the kernel walk in `s22_threads::guarded`, whose
  undo closes that stream. Without `errfunc` nothing changes (no call-out can end the thread mid-walk).
- D-22.36's `patterns::CALLOUTS` counter and its check in `backtrace::handler_possible` are removed.
- The differences fragment `a-thread-exit-inside-a-glob-call-out.md` is withdrawn (handlers, join values and
  descriptors now match the reference).

## Audit of glob's state across a call-out

No lock held. Held: the kernel walk's open directory stream (fd + buffer; `errfunc` runs between its reads),
now closed by the undo; the walk's heap blocks (patterns, paths so far, entries being read, the NUL-terminated
copy passed to the call-out), not released; with `GLOB_ALTDIRFUNC`, the caller's handle (caller code is not run
from the cleanup phase).

## Reference probe (glibc 2.39, black box, mei)

`crates/core/tests/oracle/glob_callout_exit.c` (`-DCOUNT_MALLOC` replaces malloc and counts blocks; `GLOB_TRACE=1`
traces the call-outs). Every call-out x exit/cancel: handler runs, join 5 / -1, fds +0, 3-9 heap blocks left.

## Open

- RULING NEEDED: accept the walk's heap blocks staying allocated on such an exit (the reference leaves 3-9
  blocks too; D-14.6 has the same gap for nftw), or fund a rewrite that keeps every walk buffer in the guard's
  state. Tracking on every Rust allocation was rejected (cost on every allocation).

## Jobs (mei, role s3)

`glob-callout-thread-exit-gate` (direct tier), `glob-callout-thread-exit-plants`
(handoff/GLOB-CALLOUT-THREAD-EXIT-plants.txt, 2 plants).

## State after the first gate (dab2d00a5; SUPERSEDED: glob-callout-thread-exit-gate, -plants, -plants-2)

- Fixed since (this head): `crates/core/tests/s14_search_clauses.rs` glob call-outs `"C-unwind"` -> `"C"` (5
  E0308s); `from_mode(0)` -> `0o000` (clippy). The plants file's command is now
  `cargo test -p niji-products --test runtime forced_unwind_products::` (plants-1 named a wrong package).
- **Open defect (the real work left):** the new test fails: the libniji build (plain, no unwinder) prints
  `warm-up` and `returns`, then on the first exit (`stat-exit`: `pthread_exit` inside `gl_stat`, `GLOB_ALTDIRFUNC`,
  pattern `x*` with `GLOB_MARK`) dies with SIGABRT and `free(): invalid pointer` on stderr. Not D-22.23's message,
  so the walk no longer aborts; something frees a bad pointer on (or after) the buffers-only exit. Plants-2's
  baseline failed on the same test.

## Next step

1. Sync the role, `cargo xtask so`, then reproduce on mei with the kept scratch
   `target/niji-forced_unwind-glob-callout-830584-0/glob-plain.niji` (LD_LIBRARY_PATH = the products dir the test's
   `products()` returns; `GLOB_TRACE=1` traces the call-outs). A traced run with a guessed products path printed
   nothing: use the test's path.
2. Suspects, in order: (a) the oracle's `globfree(&g)` is skipped, but `g` is a stack `glob_t` in the exited
   frame, so not that; (b) the buffers-only exit's TLS/thread teardown freeing a block the abandoned Rust frames
   own (e.g. the thread's errno/locale state pointing into them); (c) `AltAccess::stat_with`'s `st` buffer or the
   `z(path)` copy. Bisect by making `act()` exit at `AT_OPENDIR` only, and by running the same exit from a thread
   with no glob on the stack.
3. Rerun the gate and plants (`handoff/GLOB-CALLOUT-THREAD-EXIT-plants.txt`) on the fixed head.
