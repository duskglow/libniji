# SYSCALL-WRAPPER-PLAIN-PATH: handoff (end of leg 4, run SYSCALL-WRAPPER-PLAIN-PATH-2)

Branch `task/syscall-wrapper-plain-path-2` (continues `task/syscall-wrapper-plain-path`), based on next 2256b9aa0.
Role keke:~/w/n3. Premise challenge #9559 accepted (05:38Z): a real write paid +13 (the +46 was a zero count).
Plan (a) zero count on the direct path, (b) one-way process byte `niji_machine_cancel_live` set before the request is
posted, (c) the stat family as direct entries: all done.

## Leg 4 (this run)

1. gate10 (c9b6b633a) failed and after6 exited 5 for ONE cause: `csys/src/machine/stat.S` had no `.note.GNU-stack`
   section, so libc.so.6 got PT_GNU_STACK with PF_X and the loader refused it ("asks for an executable stack") in
   every dynamic program. Fixed in 4e0a768dc (the note, as every other machine .S file); plant `stat-gnu-stack`.
2. plants5's two WARN-NO-MSG: `read-plain-never` (`cmpb $1`) inverted the test, so after a request read took the
   plain path and `s22_cancel` failed before `s22_cancel_fast`; rewritten as `jne 3f` -> `jmp 3f` (read never plain)
   with msg `FAIL: read .*over the ceiling`. `cancel-flag-store`: msg widened to `conformance s22_cancel.*`
   (the first program of the family to fail is named in the panic). Plants file keke:~/work/SYSCALL-WRAPPER-PLAIN-PATH-2/plain.plants (7 plants).
3. PLAIN_CEILING 30 -> 29 (c75b01a91): s22_cancel_fast measured read 24, write 27, pread 24, pwrite 27 (plain),
   36/39 (full), identical in three runs.
4. D-22.37 carries the stat family's counts (cc63f6835).

## Measured (keke, wl_percall WL_LINK=dynamic, base 2256b9aa0, job syscall-wrapper-plain-path-2-after1, c75b01a91)

glibc / before -> after, instructions per call (13 of harness included): write_1_devnull 21/34 -> 20,
write_0 21/67 -> 20, read_0 21/67 -> 20, fstat_ok 18/27 -> 17, stat_ok 26/35 -> 21, fstatat_ok 22/35 -> 20,
statx_ok 26/47 -> 21; error rows: write_ebadf 25/73 -> 59, fstat_ebadf 22/44 -> 40, stat_enoent 29/52 -> 44.
builtin.c: no row slower than base (fstat/stat/fstatat as above; every other row equal within 0.1).
Decision rule (success rows at most 1.05x glibc, no row slower): met.

## Not done / do not do

- Error tails are above the reference (59/25, 40/22, 44/29): `niji_plain_fail` / the read-write error exit go
  through `ret::raw_zero` (Rust errno store). Next story candidate: an errno store on the cold tail without the
  generic path; stat ENOENT is common (path searches). Measure first.
- `docs/codemap/symbols.tsv` is train-owned: do NOT regenerate it here.
- `__read`, `__write`, `__pread64` still go through the Rust slices (EFAULT for a NULL buffer): INFORMATIONAL.
- `close` plain path: not done (34 instr/call on both paths in s22_cancel_fast; measure first).

## Jobs (keke, head of the code: c75b01a91; later commits are records/handoff only)

`syscall-wrapper-plain-path-2-gate1`, `-plants1` (7 plants: 6 CAUGHT, read-plain-never WARN-NO-MSG), `-plants2`
(read-plain-never rerun with the program output printed: CAUGHT on the ceiling message), `-after1`; results
handoff/SYSCALL-WRAPPER-PLAIN-PATH-2-plants.txt. Superseded: the first run's gate10 (execstack),
plants5 (2 WARN-NO-MSG, the plants mis-aimed), after6 (exit 5, execstack).

## Exact next step

None for this story: gate1, plants1+plants2 and after1 are green on c75b01a91 (later commits: records and handoff
only). It lands. Follow-up: the error-tail errno cost above.
