# SYSCALL-WRAPPER-PLAIN-PATH: handoff (end of leg 3)

Branch `task/syscall-wrapper-plain-path`, based on next 2256b9aa0. Role keke:~/w/r2 (synced at c9b6b633a). Premise
challenge #9559 accepted by the coordinator (05:38Z): the +46 on write_4k_ref was the zero count; a real write paid +13.
Plan (a) zero count on the direct path, (b) a one-way process-wide "cancellation ever requested" byte set before the
request is posted, (c) the stat family as direct entries: all in scope and done.

## Measured before (keke, next 2256b9aa0, `validation/wl_percall.sh`, libniji dynamic, instructions:u per call)

Job `syscall-wrapper-plain-path-before`; spec keke:~/work/SYSCALL-WRAPPER-PLAIN-PATH/sysw.c.
glibc / libniji: write_0 21/67, write_1_devnull 21/34, write_ebadf 25/73, fstat_ok 18/27, fstat_ebadf 22/44,
stat_ok 26/35, stat_enoent 29/52, fstatat_ok 22/35, statx_ok 26/47. Harness overhead 13 per call.
After1 (read/write only): write_0 67 -> 20, write_1 34 -> 20, write_ebadf 73 -> 59. After3: see the report json.

## Decision rule (stated before the change)

Keep only if write_0/write_1 and fstat/stat/fstatat/statx are at most 1.05x glibc, no other sysw.c or builtin.c row
slower, cancellation/errno/restart tests green and plants caught. Decision row D-22.37.

## In the branch

1. machine/points.S: read/write/pread/pwrite plain path (flag `niji_machine_cancel_live` clear: the bare system
   call), cancel.rs `request` sets the flag first, `internal` redirects a PC in a plain window.
2. machine/stat.S: fstat/stat/lstat/fstatat (+64) and statx as bare system calls; `niji_plain_fail` the error tail.
3. conformance/c/s22_cancel_fast.c: plain-path ceilings (`PLAIN_CEILING` 30; glibc's own read/write in the same
   harness measure 21-24), full-path ceilings after a request, first request vs a thread blocked in a plain read AND
   (leg 3, coordinator's note) a plain write to a full pipe, deferred and asynchronous; the forked plain-path child
   resets its failure count (the cases pass under glibc too, probed on keke).
4. Release note docs/release-notes.d/SYSCALL-WRAPPER-PLAIN-PATH.md.

## Not done / do not do

- `docs/codemap/symbols.tsv` is train-owned (precheck `train-owned` is red on a change): do NOT regenerate it here.
- `__read`, `__write`, `__pread64` still go through the Rust slices (EFAULT for a NULL buffer with no system call):
  INFORMATIONAL.
- `close` plain path: not done (optional, measure first).

## Jobs (keke)

gate6 (bdb4e01a9) killed before its verdict to sync the blocked-write test. gate7 (d5b77eaeb) FAILED in products:
stat.S entries were 16-byte aligned, contract FN-ALIGN-EXPORTS (D-4.33); fixed in b34b90582 (`.p2align 6`). plants2
and after3 died with it. gate8 (b34b90582) was stopped: its tree still had D-22.37 hand-written into the generated view
plan/07-decisions/s22-threads.md; the row is now records/decisions/D-22/D-22.37.toml. gate9 and plants4 (32b5568fe) were stopped: lab-names (a lab host named in the record); fixed in
c9b6b633a. PENDING on c9b6b633a: `syscall-wrapper-plain-path-gate10`, `-plants5` (plants file
keke:~/work/SYSCALL-WRAPPER-PLAIN-PATH/plain.plants, 6 plants: flag store, plain redirect, write error test, read
never plain (ceiling), fstat error test, plain_fail errno) and `-after6` (counts vs 2256b9aa0, sysw.c spec).

## Exact next step

Read gate10, plants5 and after6 (stat-family rows into D-22.37 and the report); if PLAIN_CEILING should be tightened set it to the measured plain read/write + 2
(the `plain path` lines of s22_cancel_fast in gate10's log); then `cargo xtask precheck --jobs <labels> --head <sha>`.
