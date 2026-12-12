# AIO-SUSPEND-SIGNAL: aio_suspend ends with EINTR when a handler runs, under load too

Branch `task/aio-suspend-signal`. Code as of 50f72bc20 on origin/next 8229f8135. Role keke:~/w/r2 (4 cores).

## The windows found (aio.rs `suspend`, before the fix)

1. A handler runs after the call's checks (the `DONE` snapshot and the in-progress scan) but before the futex
   syscall is entered. The kernel sees no interrupted wait, so the call sleeps out its timeout. Under load the
   thread is preempted there, and the handler runs on its return to user space.
2. A completion wakes the futex (return 0) and a handler then runs before the loop sleeps again. Same result.

## The fix (D-11.12, row in plan/07-decisions/s11-low-level-i-o.md)

- `csys/src/machine/restorer.S`: the restorer does `incl %fs:0x12c` (`ThreadBlock::handlers`, the former `pad`) when
  `niji_machine_owned` is set, and redirects a saved RIP inside [`niji_machine_intr_window`, `_end`) to
  `niji_machine_intr_exit` (-EINTR). The same file adds `niji_machine_syscall_intr` (block: cancel word, mark, nr,
  6 args; compares the count with the mark, tests the cancel word, then `syscall`) and `niji_machine_intr_bounds`
  (`cancel.rs` `internal` redirects a due cancel in the window to -ECANCELED).
- `sys.rs`: `IntrCall`, `HandlerMark`, `handler_mark()`, `futex_wait_intr` (plain CP futex when not owned).
  `aio.rs` `suspend` takes the mark before its first check; `wait_until` uses `futex_wait_intr`.
- `csys/include/niji_csys.h` declares both new functions (static K5; the block is `const void *` because the csys
  audit reads a one-line struct definition as a function body).
- Test: `conformance/c/s11_aio_listio.c` `handler_before_sleep` (aiocb on a PROT_NONE page; the SIGSEGV handler
  restores it and raises SIGUSR1 with SA_RESTART; the call must return -1 EINTR at once, else `FAIL 24`).
- Plants `handoff/AIO-SUSPEND-SIGNAL-plants.txt` (run through `affected --only conformance:s11_aio_listio`, so the
  program's stderr is in the log): no-count, no-check, no-mark: 3 of 3 CAUGHT (`aio-suspend-signal-plants-4`).

## Results

- Gate `aio-suspend-signal-gate-3` (29d4215ed): 11187 tests passed, 0 failed, conformance 167/167; red only on
  static (release-note front matter), fixed in 50f72bc20 (static clean on the role). `aio-suspend-signal-gate-4`
  on the final head: see the hand-back.
- Repro (`aio-suspend-signal-counts`, head content): idle libniji 50/50 EINTR, reference 50/50. Loaded (+8 busy
  loops, load ~22 on 4 cores): every libniji run returned -1 EINTR at about 100-109 ms with handler=1, but 11/50
  processes then **exited 1**; the reference 50/50 (the first leg saw 4/50).
- Base 8229f8135 (`aio-suspend-signal-counts-before`, kind baseline, load ~60): aio_suspend gave -1 EINTR in all
  100 runs (this probe did not reproduce the original lost signal; the deterministic test and plants show the
  window). But the base also **exits 1** in 3/50 idle and 2/50 loaded runs, and its stderr shows
  `after write: hcount=1 r=-1 e=4` right before `return`: main returns 0, and the status changes later, on the
  exit path (a worker still completing the read at exit?). Pre-existing, not from this change. Its own story.
- Bench cbench_aio, ns/op (time only: these rows have no instruction counters; host loaded, advisory):
  aio_read_suspend_64 / _4k / lio_listio_wait_16x4k: base 50861 / 52836 / 83821, head 47991 / 48912 / 83094,
  glibc 42579 / 45936 / 66945. No row is slower.

## Exact next step

1. Read `aio-suspend-signal-gate-4` (final head); fix anything red.
2. Separate story: a libniji process that returns 0 from main exits 1 now and then while an aio_read worker
   finishes (probe `~/work/AIO-SUSPEND-SIGNAL/repro.c` on keke; base and head both do it).

## Open questions / rulings

- The restorer now runs code before `mov $15,%rax; syscall`. Unwinders that pattern-match the restorer bytes,
  instead of using its CFI ('S' FDE present), no longer recognise it. Recommend accepting (the FDE is there).
- Internal signals (cancel with cancellation disabled, set*id broadcast) also return through the restorer, so they
  too now end aio_suspend with EINTR anywhere in the call (before: only during the futex sleep).
