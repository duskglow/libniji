# SYSINFO-NULL-EFAULT: sysinfo hands the kernel the caller's pointer

Branch `task/sysinfo-null-efault` (base origin/next `faad8ee91`). Role keke:~/w/n1 (Zen 1).

## What changed

- `sysinfo` (crates/boundary/src/posix/s24_system.rs) is now a thin wrapper: the caller's pointer, NULL included,
  goes straight to SYS_sysinfo; the kernel fills the caller's structure and answers NULL with EFAULT.
  Before, the wrapper made the call into a buffer of its own (`CSys.sysinfo()`) and `ret::store` turned a NULL
  destination into EFAULT afterwards: the caller already got -1/EFAULT, but the kernel (and strace) saw a valid
  buffer and success. Premise detail flagged as info (#9059): the brief said the call "reports success"; only the
  traced call differed.
- Test `s24_6_c_2_caller_pointer` (crates/core/tests/s24_system_clauses.rs, next to `s24_6_c_2`): a forked child
  under a seccomp filter: SYS_sysinfo with NULL gets marker errno 121 (the call was made, with NULL, and its result
  reported), with the caller's address it runs, any other address gets 120. The parent also checks
  `sysinfo(NULL)` = -1/EFAULT unfiltered. Uses x86_64 numbers throughout (as `s24_6_c_6_syscall_numbers`); a
  `target_arch` cfg was rejected by arch-audit.
- Release note docs/release-notes.d/SYSINFO-NULL-EFAULT.md.

## Proof

- Probe (probe.c: sysinfo(NULL), then sysinfo(&si); stock dynamic, libniji static from target/niji), strace:
  stock `sysinfo(NULL) = -1 EFAULT (Bad address)` / `sysinfo({uptime=..., ...}) = 0`;
  libniji identical lines (before the fix libniji showed `sysinfo({uptime=..., ...}) = 0` for NULL).
- Plants (handoff/SYSINFO-NULL-EFAULT-plants.txt, job sysinfo-null-efault-plants2): own-buffer (old wrapper),
  null-no-call (EFAULT without the call), result-dropped (error turned into 0): 3 CAUGHT.
  Plants ran on 2c59b6625; the final head only adds the release note and this handoff.
- Direct gate: sysinfo-null-efault-gate2 on the final tree. Static and clippy clean.

## Same shape elsewhere (listed only, not changed, per brief)

`ret::store` / `ret::store_into` with a NULL destination make the call into a temporary and then report EFAULT,
so a tracer sees a valid buffer. Sites backed by a system call: s24_system.rs getrlimit/getrlimit64 (prlimit),
getrusage, sched_getparam (x2), sched_rr_get_interval, uname; s23_time.rs clock_gettime, getitimer,
timerfd_gettime (also ftime, timer_gettime); s13_filesystem.rs stat family (27 sites, store_into); s18_processes.rs
(7), s20_signals.rs (2), s25_ipc.rs (3), s15_sockets.rs (1), s19_terminals.rs (1), s12_stdio.rs (2). s22_threads.rs
(26) are mostly library-only attributes. Whether each should pass NULL through is a per-call decision (strace
groups 1-2 of the Aqours report).

## Next step

None for this story: land after the gate. Do not redo the probe or plants.
