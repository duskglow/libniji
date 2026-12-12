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


## The abort the first gate found (fixed, D-22.39)

`free(): invalid pointer` came from `kernel-errfunc-exit` (not `stat-exit`: the earlier reading was a stale
products dir). The exit without an unwinder `siglongjmp`ed to the oracle's C `pthread_cleanup_push` buffer first
and ran the old-style records (the glob guard's undo) only after the last buffer. By then the buffer's handler had
run on the dead glob frames, so `guard_undo` read an overwritten `Option<DirStream>`. `cancel::fallback` now runs
the records below the buffer (newer frames) before the jump, the order the forced unwind's stop function already
uses. This fix is in shared code: it also covers `nftw`/`ftw` and `qsort` guards under a C cleanup buffer. Plant
`exit-records-before-buffer` removes it.

Decisions are records now (`records/decisions/D-14/D-14.26.toml`, `D-22/D-22.39.toml`); the views under
`plan/07-decisions/` are train-owned and match the base.

## Jobs (mei, role s3)

`glob-callout-thread-exit-gate-2` (direct tier), `glob-callout-thread-exit-plants-3`
(handoff/GLOB-CALLOUT-THREAD-EXIT-plants.txt, 2 plants). SUPERSEDED: `-gate`, `-plants`, `-plants-2` (older heads).

## Bench bar

The bench's glob rows (`cbench_patterns` glob_1000_sorted/nosort) pass no `errfunc`, so the guard is not on their
path. Their only change is that the open stream is reached through `KernelAccess::held`. No before/after
instruction count was taken in this leg (see the hand-back).


## Next step (leg 3)

State at this head: the fix works (repro on mei: every libniji line matches the reference, fds +0), precheck's
static and health findings are fixed (fs-order marker, long line, records), `glob-callout-thread-exit-gate-2` was
still running on 5f04c6246 at the refresh (read `~/logs/glob-callout-thread-exit-gate-2.log` on mei for other
failures; it is SUPERSEDED once the head moves). `glob-callout-thread-exit-plants-3` (5f04c6246): 1 CAUGHT,
2 SURVIVED, both understood:

- `glob-undo-keeps-dir` (dropped from the plants file): the kernel walk closes its held stream before each
  `opendir`, so after an open failure `errfunc` runs with nothing held. A stream is held during `errfunc` only after
  a `getdents` error, which no test can provoke. The guard stays for that case; report the untested undo as
  INFORMATIONAL (coverage gap), not a plant.
- `exit-records-before-buffer` survived because the glob test catches D-22.39 only through stack garbage
  (nondeterministic). **Do:** add a deterministic line to `crates/core/tests/oracle/glob_callout_exit.c`, e.g.
  `records-exit`: thread body `pthread_cleanup_push(handler,'2')` then a `__attribute__((noinline))` inner function
  that registers an old-style record (`_pthread_cleanup_push(&buf, handler, &'1')`, the exported ABI symbol;
  declare a 4-word buffer and the prototype in the C file if `pthread.h` does not declare it, and check it compiles
  against both libraries) and calls `pthread_exit`. Expected `order=12` (the newer frame's record first). Probe the
  reference first (black box); the mutant gives `order=21`. The Rust test compares every line to the reference, so
  only the doc comment needs the new line named. Then tighten the plant's `msg:` if needed.
- Then: commit, sync, gate (`-gate-3`) and plants (`-plants-4`, new RAM dir plants-4) on the final head, precheck
  with `--jobs --head`, hand back. Bench bar: glob bench rows pass no `errfunc` (guard off their path); no
  before/after counts were taken: say so, or run `cargo xtask bench --compare --counters cbench_patterns` if calls allow.
