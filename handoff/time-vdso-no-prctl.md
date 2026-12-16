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

## Jobs (keke; all on code head a7bbf586d; later commits are prose in handoff/ only)
- `time-vdso-no-prctl-2-tvnp2-gate-2` (direct tier): rc 0; 24 suites, 11971 passed, 0 failed; conformance 93 passed.
- `time-vdso-no-prctl-2-tvnp2-plants-4` (plants file `handoff/TIME-VDSO-NO-PRCTL-2-plants.txt`, dir
  /dev/shm/claude/TIME-VDSO-NO-PRCTL-2/plants-4): 1 plant, CAUGHT by `s7_7_c_0` (restoring `rdtsc` in `Sys::tsc`).
- `time-vdso-no-prctl-2-tvnp2-counts-after-2`: rc 0, compared below. Command:
  `cargo xtask bench --compare --counters --runs 5 cbench_time cbench_opt --rows cbench_time/localtime_r_new_york,cbench_time/mktime_new_york,cbench_opt/gettext_found,cbench_opt/gettext_language_steady`
- `cargo xtask precheck --jobs <the three> --head a7bbf586d`: GREEN (38 checks).
- SUPERSEDED: `tvnp2-gate`, `tvnp2-plants-3`, `tvnp2-counts-after` (rc 0 on ee59b373a, but stale to precheck
  after a role sync rewrote `.issued`), `tvnp2-plants` (wrong RAM dir, refused), `tvnp2-plants-2` (mutant did
  not compile under deny(unsafe_code)), `tvnp2-counts-before`, `-before-2` (wrong bench arguments). Baseline
  `tvnp2-counts-before-3` on inherited head 08401c5.

## Counts (instructions per call, libniji; baseline 08401c5 -> a7bbf586d; glibc in brackets)
- localtime_r_new_york 393.7 -> 393.8 [6552]; gettext_found 654.2 -> 641.8 [453]
- mktime_new_york 766.9 -> 855.7 (+88.8, +11.6%) [1513]
- gettext_language_steady 637.8 -> 766.5 (+128.7, +20.2%) [453]; ratio to glibc 1.41 -> 1.69
- Cause: one coarse vDSO clock read per gate use now that `Sys::tsc` is 0. Accepted as the cost of not
  faulting (coordinator rule for review question 2); RULING NEEDED in the hand-back (recommend accept, with a
  follow-up for a cheaper safe time source).

## State and next step
Leg 3 done: jobs rerun and green, precheck GREEN, handed back COMPLETE with RULING NEEDED on the gate cost.
Next (coordinator): the ruling on the cost; then review round 2.

## Follow-ups (not this branch)
- Remove the now-inert gate (`recheck::TscGate`, `tsc_allow`/`tsc_holds`, intl `memo_tsc`, `Sys::tsc`, csys
  `rdtsc.S`) if the counts show it costs instructions with tsc 0.
- Review notes 1 (vdso_reads_precise_clocks guesses from the clock source name) and 2 (raw `syscall` option as int:
  moot now that nothing records) remain open as follow-ups.
- `time()` (+35) and `gettimeofday()` (+61) instructions above glibc (previous run's counts).
