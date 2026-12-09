# SYSCALL-WRAPPER-PLAIN-PATH: handoff (leg 1 of the run, findings and design; no product code changed yet)

Branch `task/syscall-wrapper-plain-path`, based on next 2256b9aa0. Role keke:~/w/r2. Premise challenge flagged as #9559.

## Measured (keke, next 2256b9aa0, `validation/wl_percall.sh`, libniji dynamic, instructions:u per call, sd 0.00)

Job `syscall-wrapper-plain-path-before`. Spec: keke:~/work/SYSCALL-WRAPPER-PLAIN-PATH/sysw.c (copy of this leg's scratch
probe; run it again with `--spec` for the after numbers).

| case | glibc | libniji | note |
|---|---|---|---|
| write_0 (= the sweep's `write_4k_ref`: `write(1, buf, 0)`) | 21 | 67 | count 0 takes the Rust `niji_write_rest` path |
| write_0_null, read_0 | 21 | 67 | same |
| write_1_devnull, write_4k_devnull | 21 | 34 | the direct entry (machine/points.S) |
| write_ebadf | 25 | 73 | error path |
| fstat_ok / fstat_ebadf | 18 / 22 | 27 / 44 | |
| stat_ok / stat_enoent | 26 / 29 | 35 / 52 | |
| fstatat_ok | 22 | 35 | |
| statx_ok | 26 | 47 | |

Traces (job `syscall-wrapper-plain-path-trace`, `validation/wl_trace.sh --list`): the harness overhead is 13 per call
for write/fstat (34 - 21), so glibc's write is about 8 instructions and its fstat about 5: bare system-call stubs.
libniji: write 21 (owned byte 2, %fs:0xa0 load+test 3, count test 2, NULL test 2, add+mov 2, call window 1, window
load/and/cmp/je 4, syscall+ret 2, result test 3); write count 0: 54; fstat 14 (Rust export: frame, NULL test, call to
the C veneer `niji_sys_fstat` (endbr, mov, syscall, ret), decode 2, result test); stat 19; statx 27 (`from` 6: the
KStr path conversion).

**So the premise is half right:** every real write pays +13, not +46 (that is the zero count); 1.05x on these rows
means within one instruction of a bare system-call stub.

## Black-box probe (keke:~/work/SYSCALL-WRAPPER-PLAIN-PATH/probe.c; glibc vs libniji, run through libniji's ld.so)

- stat family: libniji == glibc on every edge (NULL path, NULL buffer, NULL path with AT_EMPTY_PATH = EFAULT on this
  kernel, bad flags/mask EINVAL, EBADF before EFAULT), and each answer is the kernel's own. A bare system call keeps
  all of them. Keep the statx ENOSYS fallback (`statx_from_fstatat`) on the error path.
- read/write/pread/pwrite with a NULL buffer and count > 0: **libniji -1 EFAULT with no system call; glibc passes it to
  the kernel** (`write(/dev/null, NULL, 5)` = 5, `read(/dev/null, NULL, 5)` = 0, `write(-1, NULL, 5)` = EBADF; libniji
  EFAULT for all). No differences row records this: an unrecorded ABI difference, a libniji bug, fix in the open.
  count > isize::MAX: both EFAULT (the kernel's access_ok), so that test can go too.

## Decision rule (stated before the change)

Keep a change only if: write_0 and write_1 at most 1.05x glibc (<= 22), fstat/stat/fstatat/statx at most 1.05x; no
other measured row in sysw.c or builtin.c slower; cancellation, errno and restart tests green plus plants caught.

## Design (next leg implements)

1. **Plain cancellation points.** A process-wide byte `niji_cancel_live` (own .data section beside
   `niji_machine_aio_used`; add it to crates/libc-so/startup-state.list like that one), set by `cancel::request`
   (crates/boundary/src/cancel.rs) BEFORE its `fetch_or(CANCEL_REQUESTED, AcqRel)` (that RMW's release orders the
   store; `set_state` reads the word with AcqRel, the target of a signal sees it after the kernel entry). Never cleared.
   read/write/pread/pwrite entries become:
   `cmpb $0, niji_cancel_live(%rip); jne <the current entry body>; movl $NR,%eax; [movq %rcx,%r10]; syscall;
   <plain_end>: cmpq $-4095,%rax; jae 1f; ret; 1: movq %rax,%rdi; jmp niji_cancel_point_fail`, plus a per-entry
   cancelled exit `movq $-125,%rax; jmp 1b`. 7 instructions on the plain path (glibc about 8).
   No argument tests on the plain path: the kernel's answers are glibc's (probe above). Make the Rust rest paths agree
   (NULL with count > 0 passed to the kernel, not EFAULT) or record why not.
2. **Handler.** `internal` in cancel.rs compares the saved PC with one window; give `niji_machine_cancel_bounds` a
   table: the shared window plus, per plain entry, [entry start, plain_end) and its cancelled exit. A request that
   arrives after the load of `niji_cancel_live` (seen 0) is sent with the internal signal (flag already set), so the
   handler redirects in [entry, syscall]; after the syscall returned the request stays pending (as today).
   Self-requests (no signal) set the flag first, so the next point takes the full path and checks the word.
3. **close**: already plain before the system call; its post-call word check (owned, %fs, load, and, cmp: 8) can be
   gated by the same byte (`cmpb $0,niji_cancel_live; je` result test).
4. **stat family**: direct assembler entries (fstat/fstat64, stat/stat64, lstat/lstat64, fstatat/fstatat64, statx) in
   the machine class, `export! { asm ... }` like `write`: argument moves, `syscall`, `cmpq $-4095; jae fail; ret`, fail
   = one cold shared tail setting errno (statx: -ENOSYS goes to the Rust fallback). Better still, if cheap: a column
   in csys/syscalls.tsv (D-X.25 generator, xtask/src/csys/veneer.rs) that emits such a direct export, so every plain
   wrapper gains (the brief asks for the shared fix); decide by how many exports it covers.
5. Tests: extend the cancellation tests (find with `grep -rln niji_machine_cancel crates/core/tests`): a pending
   deferred cancel at write/read on the plain path after the first `pthread_cancel`, a cancel while blocked in a plain
   read (pipe, other thread cancels), EINTR (SA_RESTART off) and an error return set errno. Per-call bound: the
   instr_limits rows (grep `instr_limits` in crates/core/tests) for write_0, write_1, fstat, stat, statx.
   Plants (docs/plants.md lines): drop the flag store in `request`; drop the handler's plain-window table; return
   without errno on the fail tail; restart path (jae target) wrong.

## State after leg 1 (head 8cebae326 + this note)

Steps 1 and 2 are implemented (WIP commits): points.S plain path for read/write/pread/pwrite with no argument tests
on either direct path, `niji_machine_plain_bounds` (12 words) in points.S, `niji_machine_cancel_live` (own .data
section, startup-state.list entry), cancel.rs (`request` sets the flag; `internal` checks the plain windows), ffi.rs
and niji_csys.h declarations, s11_lowio.rs rest-path comments. Close (step 3) is NOT changed.

Measured, job `syscall-wrapper-plain-path-after1` (keke, new 2c31c8f93 vs base 2256b9aa0; the later commits change
only a header declaration and the handler's lookup): write_0 67 -> 20, write_0_null 67 -> 20, read_0 67 -> 20,
write_1_devnull 34 -> 20, write_4k_devnull 34 -> 20 (glibc 21: 0.95x), write_ebadf 73 -> 59 (glibc 25). Stat family
unchanged (step 4 not started).

Jobs: `syscall-wrapper-plain-path-gate` (rc 1: csys-gen-check; fixed by the niji_csys.h declarations, csys-gen
then writes nothing), `-gate2` (clippy indexing_slicing in cancel.rs; fixed in 8cebae326; killed), `-gate3` (started
on a stale sync; killed). **`syscall-wrapper-plain-path-gate4`** runs on the synced head 8cebae326: read it first.

Expect in gate4: any existing test asserting EFAULT for read/write with a NULL buffer and a count now fails; that is
the intended parity fix (glibc passes it to the kernel): change the test to the kernel's answer and say so in the
commit, or, if the test cites a decision, RULING NEEDED.

## What not to redo

The attribution and probe above. timer_settime (in the brief's text, not its Done line) is not looked at.

## Exact next step

1. Read gate4 (`~/bin/jobwait syscall-wrapper-plain-path-gate4` on keke); fix what it names.
2. Tests (step 5) and the plants file `docs/plants.md` lines for: flag store removed in `request`; plain-window loop
   removed in `internal`; `jae 1f` on the plain path changed to `jb 1f` in write; a blocked plain read in a second
   thread cancelled by pthread_cancel (must return, not hang: use the repo's hang guard). Find the cancellation tests
   with `grep -rln 'pthread_cancel' crates/core/tests` (oracle/*.c and the *_products.rs drivers).
3. Step 4 (stat family direct entries) and step 3 (close), re-measure with sysw.c (`--base 2256b9aa0...`), add the
   per-call bounds, a D-22 decision row (reserve the id with `ops reserve`), a release note
   `docs/release-notes.d/SYSCALL-WRAPPER-PLAIN-PATH.md` (NULL-buffer behaviour now the kernel's), then precheck.
