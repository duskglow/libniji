# COUNT-ENV-LENGTH: why identical products count differently between kits (#56, #9140)

Branch `task/count-env-length`, head: see the hand-back. Role keke `~/w/n1` (AMD EPYC 7551, Zen 1). Probe scripts:
keke `~/work/COUNT-ENV-LENGTH/` (`envprobe.c`, `setup.sh`, `run.sh`, `prove.sh`, `cur.sh`), results in
`/dev/shm/claude/COUNT-ENV-LENGTH/probe/` (`out.tsv` the sweep, `prove.txt` the proof).

## Where the counter lives

`execcount.c` was in neither repository: it lived only in each snapshot kit on the hosts
(`~/work/snap-<serial>/startup/execcount.c`, copied kit to kit; one version, md5 b90e151b, since 11-29), compiled by
the kit's `startup.sh` and `startup215.sh`. It is now `tools/snapshot/kit/execcount.c`. The bench rows
(`bench/c/cbench_startup.c`, `startup_instr_*`) use their own counter and already give the child a fixed argv[0]
(`cbench_startup`), a fixed environment and a fixed AT_EXECFN (`/proc/self/exe`). They need no change.

## Cause

**#9140 (the 1-instruction moves) is the median, not an input.** Same inputs, back to back: libniji pie0's per-run
counts are base, +1 and +2 in about 40, 48 and 11 of 101 runs, so the median of 101 flips between base and +1 from
run to run (740708 and 740709 in three repeats). The counter adds this: a fixed-instruction user loop shows the
same spread, growing with run time (+0..2 at 0.7M instructions, +900 median at 600M; CONFIG_HZ=1000). The
startup215-zen1 minimum was 741134 (glibc 101253) in 9 of 10 snapshot runs; the 10th was 12-01.3, a loaded run
(median +8, minimum +1). A-16, A-19, A-36 and A-38 are all median moves.

**#56 is the inputs.** One input at a time, the same 21.5 products, ASLR off, minimum of 101 (sweep n = 0..64):

| input varied | libniji pie0 | glibc pie0 |
|---|---|---|
| argv[0] length | +16.5 instr/byte, linear (+1080 at 64) | alignment steps only: 0/+45/0/+11/+20 |
| environment size (one variable) | +8.2 instr/byte with a period-8 sawtooth (+522 at 64) | alignment steps only, -0..+50 |
| AT_EXECFN length (symlink, argv[0] fixed) | alignment steps only: 0/-7/-66/-73 | alignment steps only: 0/+45/+37/-8 |
| LD_LIBRARY_PATH length (extra `/`) | +22 instr/byte (+1416 at 64) | +31 instr/byte (+2008 at 64) |
| the same, environment size held | +14 instr/byte (+894 at 64) | +31 instr/byte |
| stack alignment | with ASLR off it is set by the string lengths above (the steps); with ASLR on, a static start's +1 runs go from 3% to 13%, minimum unchanged (2026) | same |
| product path +16 (PT_INTERP, LD_LIBRARY_PATH, argv[0], AT_EXECFN) as execcount ran it | +537 (pie0 and pie3) | - |
| the same, stack strings held equal | +112 | - |

The current snapshot's products (2026-12-08.1, pie0 155769) do the same: +1024 environment bytes +6760, +1024
argv[0] bytes +17104 (glibc +0 and +230).

## The change

- `tools/snapshot/kit/execcount.c`: argv is `{"prog"}` and the program runs through `execveat(9, "", ..., AT_EMPTY_PATH)`,
  so AT_EXECFN is `/dev/fd/9` wherever it lies (normalised). Each line adds `libpath_len L interp_len N`.
  `--pair RUNS LIBPATH_A PROG_A LIBPATH_B PROG_B` runs both interleaved and refuses (exit 6, before anything runs)
  LD_LIBRARY_PATH or PT_INTERP lengths that differ, because no padding removes the loader's work on them.
- `tools/snapshot/steps.toml`: the four COUNT steps (startup, startup215 on both classes) mask `instr_median`, so
  they are judged on `instr_min`. No tolerance, no bound changed.
- Test: `execcount_normalises_or_refuses` in `xtask/tests/snapshot_validate.rs`. It checks both refusals, and equal
  minimums for one no-libc program (byte loops over argv[0], AT_EXECFN and environment) under two path lengths,
  single and pair. The counting part is skipped, with a printed reason, without a user-mode counter. Plants:
  `handoff/COUNT-ENV-LENGTH-plants.txt`.

## Proof (keke, load average about 80 during it)

- Ten repeats, identical inputs, 101 runs. The old execcount's median took 5 values and the new one's 6. The
  minimum held in 9 of 10 for both (old 740708, new 740503). The 10th repeat was +4 (old) and +3 (new): under that
  load no run of the 101 came in at the base, as in 12-01.3. glibc pie0's minimum held in 10 of 10 for both
  (100881, 100859).
- The same program under a path 24 bytes longer: old +555 (740708 and 741263), new +0 (740503 both).
- Product set at a path 16 longer: old +537; new single +419 with `libpath_len 97/113 interp_len 73/89` on the
  lines; `--pair` refused, rc 6.
- Two product sets at paths of equal length, `--pair`, three repeats: A = B = 740503 each time.

## Not done; exact next steps

1. The kit adopts the counter: the next snapshot's agent copies `tools/snapshot/kit/execcount.c` from the role tree
   into `{kit}/startup/execcount.c`, or edits `startup.sh`/`startup215.sh` to compile it from `$SNAP_ROLE`. The kit
   is on the hosts, not in this branch. Expect one recorded difference on every COUNT line: lower counts (argv[0] is
   now 4 bytes; libniji pie0 about -205 at the probe's path) and the new length fields. Record it once, naming
   this story.
2. In `startup.sh`, p234 against p235 could use `--pair` (their directories are already the same length).
3. INFORMATIONAL for a story: libniji's start-up costs about 16.7 instructions per byte of argv[0] and 6.6-8.2 per
   byte of environment, where glibc's does not grow. A real 2-3 KiB environment costs a libniji start about 13-20k
   instructions (about 10% of pie0's 155.8k). The bench rows' fixed, tiny environment does not show it.

Do not redo: the sweep (out.tsv above) and the search for execcount.
