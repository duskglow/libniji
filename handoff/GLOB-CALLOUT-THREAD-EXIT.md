# GLOB-CALLOUT-THREAD-EXIT

Branch `task/glob-callout-thread-exit`, base `origin/next` (207202317). Code head proven by the jobs: 7c5d4e6de
(later commits touch only `handoff/`).

## What changed (D-14.26)

- `glob`'s five call-out types (`abi::callback::Glob*Fn`) are plain `extern "C"`, as D-14.6's other callbacks
  are: `glob`'s Rust frames have no landing pads, so `pthread_exit`, cancellation or a C++ throw in a call-out
  unwinds through them (buffers-only exit or forced unwind).
- `niji::pattern::glob::KernelAccess` keeps its one open `DirStream` in a caller-owned slot (`held`);
  `close_held` closes it. With an `errfunc`, the boundary runs the kernel walk in `s22_threads::guarded`, whose
  undo closes that stream. Without `errfunc` nothing changes (no call-out can end the thread mid-walk).
- D-22.36's `patterns::CALLOUTS` counter and its check in `backtrace::handler_possible` are removed (no D-22.23
  FATAL for this case any more).
- The differences fragment `a-thread-exit-inside-a-glob-call-out.md` is withdrawn (handlers, join values and
  descriptors now match the reference).
- D-22.39 (shared code, `cancel::fallback`): the exit without an unwinder runs the old-style records newer than a
  C cleanup buffer before it jumps to that buffer (the order the forced unwind already used). It fixed the
  `free(): invalid pointer` abort in `kernel-errfunc-exit` and also covers `nftw`/`ftw` and `qsort` guards.

## Audit of glob's state across a call-out

No lock held. Held: the kernel walk's open directory stream (fd + buffer; `errfunc` runs between its reads),
now closed by the undo; the walk's heap blocks (patterns, paths so far, entries being read, the NUL-terminated
copy passed to the call-out), not released; with `GLOB_ALTDIRFUNC`, the caller's handle.

## Tests and probes

`crates/core/tests/oracle/glob_callout_exit.c`, run by `forced_unwind_products::a_thread_ends_inside_each_glob_
call_out_as_in_the_reference` (plain and with libgcc_s): every call-out x exit/cancel, compared line by line to the
reference (heap masked), fds +0. Leg 3 added `records-exit` (D-22.39): a buffer in the thread body, an old-style
record (exported `_pthread_cleanup_push`) in a deeper frame behind a 16 KiB spacer, then `pthread_exit`. Reference
(glibc 2.39, black box on mei, both builds): `order=12`; the mutant prints `order=21`.

## Jobs (mei, role s3)

- `glob-callout-thread-exit-gate-4`: direct tier, rc 0, 10073 passed, 0 failed (gate-3 on 7c5d4e6de: the same).
- `glob-callout-thread-exit-plants-5` (`handoff/GLOB-CALLOUT-THREAD-EXIT-plants.txt`): 2 of 2 CAUGHT (plants-4 too).
- `glob-callout-thread-exit-counts-2` (final head) and `glob-callout-thread-exit-baseline` (merge base): bench below.
- SUPERSEDED: `-gate`, `-gate-2` (stopped), `-gate-3`, `-plants` to `-plants-4`, `-counts`: identical code content, but
  precheck judges a role without `.git` by mtimes, and the baseline sync round trip rewrote the code files.

## Bench bar (instructions per op, libniji static, cbench_patterns, mei)

| Row | base 207202317 | head (counts-2) | change | glibc (counts-2) |
| --- | --- | --- | --- | --- |
| `glob_1000_sorted` | 2826145.5 | 2792578.6 | -1.2% | 3381862.8 |
| `glob_1000_nosort` | 2492392.9 | 2458693.8 | -1.4% | 2654616.2 |

Dynamic libniji: 2833589.6 -> 2801720.4 and 2499597.8 -> 2467758.5 (the first head run, `-counts`: 2793328.7, 2460559.1). No row slower. The rows pass no `errfunc`
(guard off their path); the ~1% drop is not analysed (glibc's own count moved up to 0.3% between runs).

## Open

- RULING NEEDED: accept the walk's heap blocks staying allocated on such an exit (the reference leaves 3-9
  blocks too; D-14.6 has the same gap for nftw), or fund a rewrite that keeps every walk buffer in the guard's
  state. Tracking on every Rust allocation was rejected (cost on every allocation).
- Coverage gap (INFORMATIONAL): the glob guard's undo closes a stream only when `errfunc` runs after a
  `getdents` error, which no test can provoke; a plant for it (`glob-undo-keeps-dir`) cannot be caught.

## Next step

None: handed back. Do not redo the D-22.39 order test or the jobs above.
