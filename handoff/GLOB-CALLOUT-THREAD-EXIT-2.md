# GLOB-CALLOUT-THREAD-EXIT-2

Branch `task/glob-callout-thread-exit-2` (continues `task/glob-callout-thread-exit`; earlier record:
`handoff/GLOB-CALLOUT-THREAD-EXIT.md`). Code head: see the report's `head` (later commits touch only `handoff/`).

## Scope of this leg

The one blocking item of review CR-GLOB-CALLOUT-THREAD-EXIT-R1: no test reached the held-stream undo (the kernel
walk's open `DirStream` closed by the guard when `errfunc` never returns), and its plant had been dropped.

## What changed

- Why the products could not prove it: `s22_threads::guarded` runs its undo only inside the products (it needs the
  thread descriptor), and the real kernel gives no `getdents64` error on demand. So the composition moved to core.
- `niji::pattern::glob::glob_kernel(sys, guard, pattern, flags, loc, on_error, on_home)`: keeps the walk's open
  stream outside the walk and, with an error function, runs the walk under a `Guard` (new trait) whose undo closes
  it. `KernelAccess` and `close_held` are now private (the open/read/close slot cannot be misused from outside).
  New alias `ErrorFn` beside `HomeFn`.
- Boundary (`patterns.rs`): `ThreadGuard` implements `Guard` with `guarded`; `glob` and wordexp's `glob` both call
  `glob_kernel` (wordexp passes no error function, so no guard, as before).
- Test: `s14_search_clauses::s14_8_c_1` (GLOB_ERR) extended, no new test: `Faulty` fails `getdents64` (EIO, skip 1,
  count 1); the error function checks one descriptor is open on the directory (via /proc/self/fd links, unique
  scratch path, so parallel tests do not disturb it) and unwinds; a guard that catches the unwind runs the undo;
  the test then requires no descriptor left on the directory.
- D-14.26 record: the core design, the new test, ruling #11564 (heap blocks stay, as the reference and nftw).
- Comments corrected (review notes): `glob_callout_exit.c` header and `forced_unwind_products.rs` said errfunc runs
  between the kernel's reads; there it runs after an open fails. The .c header now cites D-14.26.

## Plants (`handoff/GLOB-CALLOUT-THREAD-EXIT-2-plants.txt`)

- `glob-undo-keeps-dir` (restored, now in core): the undo made a no-op.
- `glob-errfunc-unguarded`: the walk run without the guard.

## Jobs (mei, role s3), code head f7408f1fd

- `glob-callout-thread-exit-2-gate-2` (direct tier, base `origin/task/glob-callout-thread-exit`): rc 0, 5827 passed.
- `glob-callout-thread-exit-2-plants-3`: 2 of 2 CAUGHT.
- SUPERSEDED: `glob-callout-thread-exit-2-plants` (plant 2's mutant did not compile: `walk` needed `mut`);
  `-plants-2` (2 of 2 CAUGHT, code head 42fcbdb31); `-gate` (code head 42fcbdb31): rc 1, 5826 passed, 1 failed:
  xtask `plants::tests::every_build_of_a_run_gets_one_build_tag` ("copy 2 is free"). This branch does not touch
  xtask; the same intermittent failure was reported by EBC-ONE-ENGINE-LINT and CODE-HEALTH-TOOL. Flagged #11595 with a
  hypothesis, not verified (the warm-copy flock shared with a child that a parallel test thread forked before exec).
  gate-2 ran because the code changed (a line wrap the health check asked for), not to get a pass; the test passed.

## Not done (review notes, non-blocking, outside this leg's scope)

- `guarded(...).unwrap_or(Err(Failure::NoSpace))` stays (core cannot name EFAULT in `Failure`; `None` happens only
  when the body never completed, which in the products cannot return).
- The products kernel-errfunc lines are still skipped under CAP_DAC_OVERRIDE (root); the core test is not.
- D-22.39's address order for a record on an alternate signal stack: unchanged (review note, shared with the forced
  unwind's CFA comparison).

## Next step

None: handed back. Do not redo the core test or the D-22.39 work.
