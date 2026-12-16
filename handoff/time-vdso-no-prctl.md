# TIME-VDSO-NO-PRCTL (libniji#44 items 2 and 3)

Branch `task/time-vdso-no-prctl`; head: see the hand-back (two commits on `next` 41618da4).

## Measured first (on `next`, the kvm-clock build host, `constant_tsc`, explicit loader runs)
- Item 3 is not reproduced here. strace -f of a C loop of 1000 calls each (clocks 0, 1, 4, 5, 6, 7,
  `time`, `gettimeofday`) and of python3 (1000 x `monotonic`/`time`/`perf_counter`) under libniji:
  0 clock system calls, the same as glibc. `clock_gettime`, `time` and `gettimeofday` already go
  through the vDSO (`sys.rs` `vdso_fn`), falling back only where it resolves nothing. Flagged to the
  coordinator (#13113): the kanon VM's clock source, and whether glibc shows 0 there, are needed to go on.
- Item 2 is reproduced: one `prctl(PR_GET_TSC)` per process, from `Sys::tsc`'s first use (the TSC gate
  of the zone file check, D-23.6, and of gettext's recheck, D-7.14). Not from `clock_gettime`.
- Probe: `PR_TSC_SIGSEGV` survives execve, and a dynamically linked program started with it on glibc
  2.39 takes SIGSEGV (SI_KERNEL) before `main`.

## Decision in force (D-7.14 updated, D-23.6 sentence updated)
The gate keeps `rdtsc`, but the counter's state is now one byte (`TSC_OFF`) set for good by a successful
`PR_SET_TSC` (not `PR_TSC_ENABLE`) made through libniji (`prctl`, `syscall(SYS_prctl)`, `Sys::prctl_int`:
`sys::note_prctl`). No system call asks. Residual: a counter turned off outside libniji (raw syscall,
or inherited across exec) is not seen; glibc does not start such a program at all.

## Tests
`crates/core/tests/oracle/enosys_trap.c`: `NAME:kill` action, the time calls, `prctl(PR_SET_NAME)` always
allowed (libtest names its threads with it). `enosys_fallbacks`: `time_reads_make_no_prctl`,
`vdso_clocks_make_no_system_call`. `appendix_a_primitives` `k_clock_gettime`: settable clocks, `time`,
`gettimeofday` agree with the system call. Plants: `handoff/TIME-VDSO-NO-PRCTL-plants.txt`.

## Counts (instructions:u per call, probe loop included, (2M - 1M calls) / 1M, kvm-clock build host, not booked)
glibc vs libniji: clock_gettime(MONOTONIC) 337 / 349, (REALTIME) 340 / 349, (MONOTONIC_COARSE) 291 / 303,
time() 47 / 82, gettimeofday() 152 / 213, localtime(time()) with a file zone 1036 / 928.
prctl per process with a file zone: 1 -> 0 (strace). The clock paths are unchanged by this branch.

## Not done / next
- Timing on the booked Skylake-SP was not run (the clock rows' code is unchanged).
- Next (not this branch): `time()` (+35) and `gettimeofday()` (+61) are above glibc. `gettimeofday` goes
  through `clock_gettime(REALTIME)` and a division in `clock_compat`, not the vDSO's own entry
  (`Sys::gettimeofday` exists); `time` pays `vdso_fn`'s out-of-line call. A follow-up story, with bench rows.
- Item 3: rerun `probe.c`-style strace on the kanon VM when it arrives; if glibc shows 0 and libniji
  not, compare `AT_SYSINFO_EHDR` handling under that start path (PT_INTERP vs explicit loader).
