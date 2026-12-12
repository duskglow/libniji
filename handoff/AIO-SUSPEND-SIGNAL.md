# AIO-SUSPEND-SIGNAL: aio_suspend ends with EINTR when a handler runs, under load too

Branch `task/aio-suspend-signal`. Code commit fe47eeaa6 on origin/next 8229f8135. Role keke:~/w/r2 (4 cores).

## The windows found (aio.rs `suspend`, before the fix)

1. A handler runs after the call's checks (the `DONE` snapshot and the in-progress scan) but before the futex
   syscall is entered. The kernel sees no interrupted wait, so the call sleeps out its timeout. Under load the
   thread is preempted there, and the handler runs on its return to user space.
2. A completion wakes the futex (return 0) and a handler then runs before the loop sleeps again. Same result.

## The fix (D-11.12, row in plan/07-decisions/s11-low-level-i-o.md)

- `csys/src/machine/restorer.S`: the restorer does `incl %fs:0x12c` (`ThreadBlock::handlers`; it was the unused
  `pad`), but only when `niji_machine_owned` is set. It also redirects a saved RIP inside
  [`niji_machine_intr_window`, `_end`) to `niji_machine_intr_exit` (-EINTR).
- The same file adds `niji_machine_syscall_intr(&IntrCall)`. It reads its arguments from a block (cancel word,
  mark, nr, 6 args). The window compares %fs:0x12c with the mark, then tests the cancel word the way the cancel
  window does, then runs `syscall`. `niji_machine_intr_bounds` gives the internal handler its range: `cancel.rs`
  `internal` redirects a due cancel inside the window to the -ECANCELED exit.
- `sys.rs`: `IntrCall`, `HandlerMark`, `handler_mark()` (None when not owned) and `futex_wait_intr` (falls back to
  the plain CP futex when not owned). `aio.rs` `suspend` takes the mark before its first check, and `wait_until`
  uses `futex_wait_intr`.
- Test: `conformance/c/s11_aio_listio.c` `handler_before_sleep`. The aiocb sits on a PROT_NONE page, so the
  in-progress read inside aio_suspend faults. The SIGSEGV handler restores the page and raises SIGUSR1
  (SA_RESTART), and the call must return -1 EINTR at once (`FAIL 24` otherwise). `s11_11_c_0` runs it.
- Plants: `handoff/AIO-SUSPEND-SIGNAL-plants.txt` (no-count, no-check, no-mark; each expects `FAIL 24`).

## Results so far

- Job `aio-suspend-signal-repro` (keke, first commit): the timer case (the aio_products case as a standalone
  probe, scratch `~/work/AIO-SUSPEND-SIGNAL/repro.c`). Idle (load ~29 from other jobs, 4 cores): libniji 50/50
  EINTR, reference 50/50. Loaded (+8 busy loops): libniji gave the right result line (-1 EINTR, about 100 ms,
  handler=1) in 50/50 runs, but 4/50 runs **exited non-zero after printing**. Exit code not captured; cause not
  known (the exit path while a worker holds the pipe read?). The reference was 50/50.
- In that job the C test did not build (`finish` was used before its declaration). Fixed in fe47eeaa6, not yet
  run.
- Job `aio-suspend-signal-repro2` is SUPERSEDED. It ran at the same time as the gate on the same role, the gate
  rebuilt target/niji, and the products were missing.
- Started on fe47eeaa6 and running at refresh: `aio-suspend-signal-gate` (direct tier) and
  `aio-suspend-signal-plants` (`/dev/shm/claude/AIO-SUSPEND-SIGNAL/plants-1`).

## Not done

- Step 1 "before" numbers: the probe was not run on the base. It needs a tree at origin/next. Note that the
  original failure was 1 in 3 gates.
- The aio bench rows (counts): `cargo xtask bench --compare --counters <aio rows>` before and after. The fix adds
  one TLS load per suspend and about 8 instructions per handler return.
- The restorer redirect (handler between the cmp and the syscall instruction) has no deterministic test.

## Exact next step

1. `~/bin/jobwait aio-suspend-signal-gate aio-suspend-signal-plants` on keke, and fix anything red.
2. After the gate ends (never at the same time on r2): rerun `~/work/AIO-SUSPEND-SIGNAL/run.sh` (it prints the exit
   code of each failing run) as `aio-suspend-signal-repro3`. Investigate the non-zero exits: is it the probe's exit
   while the worker completes, and is it pre-existing on the base?
3. The aio counts job; then precheck, report JSON, handback-check.

## Open questions / rulings

- The restorer's code now runs before `mov $15,%rax; syscall`. Unwinders that pattern-match the restorer bytes at
  the return address, instead of using its CFI ('S' FDE present), no longer recognise it. Recommend accepting:
  the FDE is there. A maintainer may prefer a ruling.
