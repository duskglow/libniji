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

## Next step

If the gate or plants are red: read `~/logs/<label>.log` on mei and fix; the new test is
`a_thread_ends_inside_each_glob_call_out_as_in_the_reference` in `forced_unwind_products.rs`.
