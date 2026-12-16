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

## Jobs on head ee59b373a (keke)
- `tvnp2-gate` (direct tier), `tvnp2-plants-2` (plants file `handoff/TIME-VDSO-NO-PRCTL-2-plants.txt`, dir
  /dev/shm/claude/TIME-VDSO-NO-PRCTL-2/plants-2), `tvnp2-counts-after`: started, not yet read.
- SUPERSEDED: `tvnp2-plants` (wrong RAM dir /mnt/zram; keke is Zen 1), `tvnp2-counts-before`, `-before-2`
  (wrong bench arguments).
- Baseline `tvnp2-counts-before-3` (inherited head 08401c5, instructions per call, libniji column): localtime_r_new_york
  393.7, mktime_new_york 766.9, gettext_found 654.2, gettext_language_steady 637.8 (log
  ~/logs/time-vdso-no-prctl-2-tvnp2-counts-before-3.log; same column in the after log).

## Exact next step
1. `~/bin/jobwait tvnp2-gate tvnp2-plants-2 tvnp2-counts-after` on keke; fix what the gate or plants find.
   If `tvnp2-plants` is still running, kill it by PID (it is superseded).
2. Compare the after counts with the baseline above. A row that got slower is an accepted cost of correctness
   (a crash where the reference completes): put it in the report's impact as kind `cost` with the numbers, and
   RULING NEEDED if it is large (D-7.14 was an owner-approved PERF gain).
3. `cargo xtask precheck --jobs tvnp2-gate,tvnp2-plants-2,tvnp2-counts-after --head <sha>` on keke (also checks
   static/clippy for this commit; if decisions are rendered into plan/07-decisions, regenerate with the named xtask).
4. Report `handoff/reports/TIME-VDSO-NO-PRCTL-2.json`, `ops handback-check`, hand back.

## Follow-ups (not this branch)
- Remove the now-inert gate (`recheck::TscGate`, `tsc_allow`/`tsc_holds`, intl `memo_tsc`, `Sys::tsc`, csys
  `rdtsc.S`) if the counts show it costs instructions with tsc 0.
- Review notes 1 (vdso_reads_precise_clocks guesses from the clock source name) and 2 (raw `syscall` option as int:
  moot now that nothing records) remain open as follow-ups.
- `time()` (+35) and `gettimeofday()` (+61) instructions above glibc (previous run's counts).
