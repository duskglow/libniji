# AIO-SUSPEND-SIGNAL(-2): aio_suspend ends with EINTR when a program's handler runs, under load too

Branch `task/aio-suspend-signal-2` (continues `task/aio-suspend-signal`), base origin/next 8229f8135.
Role mei:~/w/s2. Decision: D-11.13 (`records/decisions/D-11/D-11.13.toml`; D-11.12 was never a record).

## Design in force (D-11.13)

- The restorer is byte for byte what it was on next (`mov $15,%rax; syscall`, signal-frame FDE): ruling #11522.
- `niji_machine_handler` (csys/src/machine/restorer.S) is the kernel's entry for every handler a program installs
  through sigaction (`crate::raw::sigaction`, the one choke point of every public route). In an owned process it
  does `incl %fs:0x12c`, moves a saved RIP inside the interruptible window to `niji_machine_intr_exit` (-EINTR),
  then `xorl %eax,%eax; jmp *niji_machine_handlers[sig]`: no frame of its own, the handler returns into the
  restorer. Probe: the kernel passes the ucontext in %rdx also without SA_SIGINFO (6.8).
- `raw::sigaction` swaps the entry in, keeps the program's handler in the table, maps the old action back,
  restores the table if the kernel refuses; installs serialised by `HandlerLock` (all signals blocked, spin).
  Queries take no lock. Internal handlers (`install_handler`/`install_action`) are not wrapped or counted.
- The window tests a due cancellation first (-ECANCELED), then the count (-EINTR), then `syscall`.
- Differences row: `docs/differences.d/behaviour/rt-sigaction-system-call-view-of-a-programs-handler.md` (the
  raw rt_sigaction view names the entry; no compat flag, reason in the row).

## Evidence

- gdb `bt` from inside a handler, binary run on the built products (target/niji libc.so.6): `#0 in_handler`,
  `#1 handler`, `#2 <signal handler called>` (pc at `niji_machine_restorer: mov $0xf,%rax; syscall`),
  raise frames, `#6 outer`, `#7 main`. libgcc `_Unwind_Backtrace` from the handler also reaches outer and main.
- `conformance/c/s20_pthread_kill.c` new checks (handler return address == kernel sa_restorer, its 9 bytes,
  sigaction's old handler) pass on libniji and on the reference (built with the system compiler, rc 0).
- `s11_aio_listio` repeat on the final program (d55624000): `aio-suspend-signal-2-repeat-idle-3` 50/50 and
  `aio-suspend-signal-2-repeat-loaded-3`/`-5` 50/50 each (pinned to 4 CPUs with 12 busy loops; host load 32). Earlier versions
  (442bdcbe4, fdac964b8) also passed 50/50 idle and loaded each. No exit 1 after main in these 300 runs.
- The program checks: a handler before the sleep (FAIL 24); cancel while asleep, and cancel before the sleep with an
  uncounted (raw-installed) SIGSEGV handler (FAIL 31); a SA_RESTART handler interrupting the sleep (FAIL 35; the
  kernel already returns EINTR for a timed futex wait); a signal injected by ptrace while the child stands on the
  window's `syscall` instruction (FAIL 44; the only deterministic trigger of the redirect).
- `aio-suspend-signal-2-test-2` on the final content (FULL path: the csys header escalates affected): niji-boundary + niji-rt unit tests,
  and `affected --only` aio_engine, aio_products, psignal_stream, s11_lowio_clauses, s20_signals_clauses,
  s22_threads_clauses + 3 conformance programs: 451 passed, 0 failed, 12 ignored; conformance 3/3.
- Plants `handoff/AIO-SUSPEND-SIGNAL-2-plants.txt`: plants-2 (442bdcbe4) 6/8, plants-3 (fdac964b8) 7/8 (no-redirect
  survived: the SA_RESTART check does not reach the redirect); final `aio-suspend-signal-2-plants-4` on d55624000
  (no-redirect against FAIL 44; no-window-cancel is caught by the plant timeout: the mutant sleeps).

## Open / not done

- The predecessor's repro (`repro.c`, a pipe aio_read completing, then main returns 0) exited 1 in a few of 50
  runs at base and head. Not reproduced by the conformance program in 300 runs here; the repro itself was not
  rerun. Separate story recommended (exit path with a worker finishing a request).
- lio_listio(LIO_WAIT) keeps its check-then-sleep window (needs SA_RESTART-aware counting): separate story.
- Built loader ignores DT_RUNPATH for a binary linked with `-Wl,-rpath=<target/niji>` (needed LD_LIBRARY_PATH).
  Not investigated.

## Exact next step

Review round 2. Optional: wrap the long lines health notes name in raw.rs/sys.rs (needs a plants rerun).
