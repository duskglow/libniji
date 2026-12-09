# SYSCALL-WRAPPER-PLAIN-PATH: handoff (end of leg 2; product code done, proof pending)

Branch `task/syscall-wrapper-plain-path`, based on next 2256b9aa0. Role keke:~/w/r2. Premise challenge flagged as #9559
(the +46 was the zero count; a real write paid +13). Head after this note: see `git log -1`; the code head is bdb4e01a9.

## Measured before (keke, next 2256b9aa0, `validation/wl_percall.sh`, libniji dynamic, instructions:u per call)

Job `syscall-wrapper-plain-path-before`; spec keke:~/work/SYSCALL-WRAPPER-PLAIN-PATH/sysw.c (rerun with `--spec`).
glibc / libniji: write_0 21/67, write_1_devnull 21/34, write_ebadf 25/73, fstat_ok 18/27, fstat_ebadf 22/44,
stat_ok 26/35, stat_enoent 29/52, fstatat_ok 22/35, statx_ok 26/47. Harness overhead 13 per call.
After (job `syscall-wrapper-plain-path-after1`, read/write only): write_0 67 -> 20, write_1 34 -> 20, write_ebadf 73 -> 59.

## Decision rule (stated before the change)

Keep only if write_0/write_1 and fstat/stat/fstatat/statx are at most 1.05x glibc, no other sysw.c or builtin.c row slower,
cancellation/errno/restart tests green and plants caught.

## What is in the branch (all committed and pushed)

1. machine/points.S: read/write/pread/pwrite test `niji_machine_cancel_live` (own .data byte, startup-state.list) and,
   while clear, are the bare system call (7 instructions); `niji_machine_plain_bounds` gives the handler each plain
   window [entry, after syscall) and its cancelled exit (-ECANCELED into `niji_cancel_point_fail`). cancel.rs:
   `request` stores the flag before its word RMW; `internal` redirects a PC in a plain window. No argument tests on
   either path; the Rust rest paths (`niji_*_rest`) now pass the buffer untested too (`sys::*_point_raw`).
2. machine/stat.S (new): fstat/fstat64, stat/stat64, lstat/lstat64, fstatat/fstatat64, statx as bare system calls;
   error tail `niji_plain_fail` (s13_filesystem.rs, errno), statx -ENOSYS to `niji_statx_rest` (the emulation).
   Rust twins are `export! { asm ... }`; ffi.rs and niji_csys.h declare the entries.
3. Tests: `s11_3_f_4` now expects EISDIR for read(dir, NULL, 1) (the kernel's, = reference) and EFAULT for /dev/zero.
   conformance/c/s22_cancel_fast.c: ceilings on the plain path (`PLAIN_CEILING` 30, PROVISIONAL) and again on the full
   path (45/40) after the first request; forked children (alarm(30) hang guard): first request vs a thread blocked in
   a plain read (deferred, async), first pending self-request at write, EINTR without SA_RESTART, restart with it;
   results() checks NULL buffers (write/pwrite /dev/null = count, read/pread /dev/null = 0, /dev/zero EFAULT).
   Driver: crates/boundary/tests/s22_threads_symbols.rs:549.

## Jobs

gate4 (old head 8cebae326) was KILLED in its test phase (products 1210 s); gate5 started on a stale sync, killed.
**`syscall-wrapper-plain-path-gate6` runs on bdb4e01a9**: read it first (`ssh keke '~/bin/jobwait --max 540
syscall-wrapper-plain-path-gate6'`, log ~/logs/<label>.log; grep FAIL/panicked). Products take ~20 min (trend alert).
Note: kill-label did not end gate4's cargo; `~/bin/kill-mine r2 --kill` did. Sync only after `kill-mine r2` is empty.

## Open questions / informational

- `__read`, `__write`, `__pread64` (glibc aliases of the same functions) still go through Rust slices: EFAULT for a NULL
  buffer with no system call. Out of scope here; INFORMATIONAL in the report (or fold in if trivial).
- `close` (handoff step 3: gate its post-call word check on the flag) is NOT done; optional, measure first.

## Exact next step

1. Read gate6; fix what it names. Expected risks: stat-family tests that asserted EFAULT for a NULL buffer/path without
   a system call (the kernel now answers; check its answer equals the probe's glibc answer, then fix the test); the
   codemap: `cargo xtask codemap --in-place` (symbols now in stat.S); `cargo xtask static`.
2. Read the s22_cancel_fast ceiling lines (`plain path` rows) from the run and set `PLAIN_CEILING` to measured + 2.
3. Plants file in $S/work (format: docs/plants.md; run `cargo xtask plants <file> --dir <new dir>` as a jobrun job on
   keke): drop the flag store in cancel.rs `request`; drop the plain-window loop in `internal`; `jae 1f` -> `jb 1f`
   after the syscall in write (points.S); `cmpb $0` -> `cmpb $1` on cancel_live in read (ceiling must catch);
   stat.S: `jae niji_machine_stat_fail` -> `jb` in fstat; `niji_plain_fail` returning 0 without errno.
4. Counts: rerun sysw.c with `validation/wl_percall.sh` against base 2256b9aa0 (job `-after2`), and
   `cargo xtask bench --compare --counters` for the sweep rows (write_4k_ref, statx_file, fstatat, fstat, stat).
5. A D-22 decision row (`ops reserve`), release note `docs/release-notes.d/SYSCALL-WRAPPER-PLAIN-PATH.md` (read/write
   NULL buffer now the kernel's answer; stat family bare system calls), report json, precheck, hand-back.
