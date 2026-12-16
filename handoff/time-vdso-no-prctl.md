# TIME-VDSO-NO-PRCTL (libniji#44 items 2 and 3)

Branch `task/time-vdso-no-prctl-2` (stacks on `task/time-vdso-no-prctl`, six commits on `next` 41618da4).
Build role keke:~/w/n2 (synced with `--base origin/task/time-vdso-no-prctl`).

## Measured first (on `next`, kvm-clock build host, `constant_tsc`, explicit loader runs)
- Item 3 is not reproduced here: 0 clock system calls under strace for C loops and python3, same as glibc.
  `clock_gettime`, `time` and `gettimeofday` already go through the vDSO. Flagged (#13113): the kanon
  VM's clock source is needed to go further.
- Item 2 was one `prctl(PR_GET_TSC)` per process from `Sys::tsc`'s first use (zone gate D-23.6, gettext D-7.14).

## Probe for review round 1, question 2 (keke, kvm-clock, 6.8; flagged #13146)
`~/work/TIME-VDSO-NO-PRCTL-2/probe/{tscprobe.c,runprobe.sh,out.txt}` on keke. TSC off with PR_TSC_SIGSEGV:
- (a) inline `syscall` instruction, then file-zone localtime: glibc completes it; the recording design took SIGSEGV
  (also from a thread and a fork child).
- (b) set in the parent, then exec: glibc-dynamic faults before main; glibc-static completes localtime; libniji
  (explicit loader) starts and took SIGSEGV at localtime.
- (c) fork after a recorded libc prctl: fine.
- On both libcs, precise vDSO clocks (MONOTONIC, REALTIME, gettimeofday) SIGSEGV with the TSC off on kvm-clock;
  COARSE and time() survive. Same on both: not a difference.

## Decision in force (D-7.14 rewritten)
Recording was not safe, so `Sys::tsc` (boundary) now always returns 0: the gates read the coarse vDSO clock
(`recheck::now`), with no rdtsc and no system call. `note_prctl`, `TSC_OFF`, its calls in raw `prctl`/`syscall`
and `prctl_int`, and the `niji_machine_rdtsc` ffi declaration were removed. Review blocking 1 (tests for the raw.rs
record calls) is answered by removal: the calls no longer exist. Its test request stays: `s7_7_c_0` children
`tsc_off_prctl` (exported `niji_prctl5`) and `tsc_off_syscall` (`niji_syscall7(157, 26, 2, ...)`) turn the counter
off, then do 4 gettext lookups and a file-zone localtime x3 + mktime. Case (b) cannot run as a test child: test
binaries start under the host loader, which faults before main with the counter off (probe above).

## Jobs (keke)
- `tvnp2-gate` (direct tier, code head ee59b373a): rc 0. Later commits change only handoff/ files and the
  D-7.14 body text (a cost sentence), no code.
- `tvnp2-plants-3` (plants file `handoff/TIME-VDSO-NO-PRCTL-2-plants.txt`, dir
  /dev/shm/claude/TIME-VDSO-NO-PRCTL-2/plants-3): 1 plant, CAUGHT by `s7_7_c_0` (restoring `rdtsc` in `Sys::tsc`).
- `tvnp2-counts-after` (ee59b373a): rc 0, compared below.
- SUPERSEDED: `tvnp2-plants` (wrong RAM dir, refused), `tvnp2-plants-2` (mutant did not compile: boundary
  denies `unsafe_code`; the plant now allows it on the mutant statement), `tvnp2-counts-before`, `-before-2`
  (wrong bench arguments). Baseline `tvnp2-counts-before-3` on inherited head 08401c5.

## Counts (instructions per call, libniji; baseline 08401c5 -> ee59b373a; glibc in brackets)
- localtime_r_new_york 393.7 -> 393.9 [6553]; gettext_found 654.2 -> 641.8 [453]
- mktime_new_york 766.9 -> 855.7 (+88.8, +11.6%) [1513]
- gettext_language_steady 637.8 -> 766.1 (+128.3, +20.1%) [453]; ratio to glibc 1.41 -> 1.69
- Cause: one coarse vDSO clock read per gate use now that `Sys::tsc` is 0. Accepted as the cost of not
  faulting (coordinator rule for review question 2); RULING NEEDED in the hand-back (recommend accept, with a
  follow-up for a cheaper safe time source).

## Exact next step (leg 3)
Role keke:~/w/n2 holds a7bbf586d (clean). Do NOT sync again before precheck: sync rewrote the role's `.issued`
at 18:34Z, after the first jobs started, and precheck's mtime scan (role has no .git) then calls every job
stale (`tested other content ... (.issued)`); that is why gate/plants/counts are being rerun. Commits after
a7bbf586d are prose only (handoff/), which precheck does not judge.
1. Running since 18:48Z on a7bbf586d: `time-vdso-no-prctl-2-tvnp2-gate-2`, `time-vdso-no-prctl-2-tvnp2-plants-4`
   (dir /dev/shm/claude/TIME-VDSO-NO-PRCTL-2/plants-4). `~/bin/jobwait` them (full labels).
2. Start the counts rerun as `time-vdso-no-prctl-2-tvnp2-counts-after-2` (kind counts) with the same bench as
   `tvnp2-counts-after` (its command was not recorded: rows localtime_r_new_york, mktime_new_york (cbench_time,
   CBENCH_ROWS), gettext_found, gettext_language_steady; `cargo xtask bench --compare --counters <bench>`, see
   docs/benchmarks.md). It waits for the gate's products lock. Numbers should match the table above.
3. `cargo xtask precheck --jobs <the three full labels> --head a7bbf586d` on the role (precheck labels are the
   full `time-vdso-no-prctl-2-...` form). Then set the report's head and jobs, commit (prose), push, no sync,
   `ops handback-check`, hand back with the RULING NEEDED on the cost (recommend accept + follow-up).
4. Deadline 20:41:50Z: at about 19:56Z with only jobs left, hand back PENDING JOBS naming them.

## Follow-ups (not this branch)
- Remove the now-inert gate (`recheck::TscGate`, `tsc_allow`/`tsc_holds`, intl `memo_tsc`, `Sys::tsc`, csys
  `rdtsc.S`) if the counts show it costs instructions with tsc 0.
- Review notes 1 (vdso_reads_precise_clocks guesses from the clock source name) and 2 (raw `syscall` option as int:
  moot now that nothing records) remain open as follow-ups.
- `time()` (+35) and `gettimeofday()` (+61) instructions above glibc (previous run's counts).
