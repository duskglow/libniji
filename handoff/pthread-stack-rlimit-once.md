# PTHREAD-STACK-RLIMIT-ONCE: handoff (shift 3)

Branch `task/pthread-stack-rlimit-once`, role n1 on keke (EPYC 7551, the CPU of the `startup_instr_c` row).
Head: the commit carrying this note. Merge base with next: c356487b9 (not merged; no merge named by the brief).

## What the branch does (decisions in force)
- D-22.31 (records/decisions/D-22/D-22.31.toml, amends D-22.9): the default thread stack size is the `RLIMIT_STACK`
  soft limit read once by both start paths (`thread::read_at_start` beside the heap's D-3.27 reads in runtime.rs);
  `default_stack()` reads lazily only in a process libniji's start code did not start. A later `setrlimit` does not
  change the default (as stock). The pre-6.7 huge-page check takes the kernel version from the vDSO `Linux` note
  (`vdso::linux_version`, checked whole), `uname` only without one.
- `niji_boundary::thread::DEFAULT_STACK` is declared in crates/libc-so/startup-state.list (WINDOW-BIN-BYTES).
- Tests: conformance/c/stack_sandbox.h (seccomp KILL on prlimit64/getrlimit/setrlimit/uname, then default threads),
  run by s22_more (static) and the new s22_stack_sandbox (dynamic, reference too), wired in s22_2_g_0;
  kernel_types::vdso_version_note_is_read_only_when_whole; k_vdso version check; rt stacks_avoid_huge_pages_before_6_7.
- plan/07-decisions/*.md are train-owned: never run records-gen output into a commit.

## Evidence (keke)
- Counts (`cargo xtask bench --counters-only --count-runs 3 --only cbench_startup`, exact): startup_instr_c base
  2206 -> branch 2236 (limit 2237 unchanged; headroom now 1); printf 65536 -> 65575, setloc 61800 -> 61815,
  wctype 62264 -> 62294; startup_kinstr_c 160215 -> 163588. Jobs pthread-stack-rlimit-once-counts-base /
  -counts-branch (branch job ran on 3582cd006's code; later commits are records/docs only).
- chronyd 4.6.1 (Debian source, --enable-scfilter; built in a scratch work dir) `-d -F 1 -Q -t 8 -u root -f /dev/null`
  in `unshare -r`: stock runs (timeout, no kill); base products: "Bad system call", killed at
  `prlimit64(0, RLIMIT_STACK)` after "Loaded seccomp filter"; branch products: rc 0, offset printed, resolver
  thread created after the filter.
- Plants: handoff/PTHREAD-STACK-RLIMIT-ONCE-plants.txt, job pthread-stack-rlimit-once-plants-2: 7 of 7 CAUGHT.
  (pthread-stack-rlimit-once-plants was stopped by me: it ran on a head before the records key-order fix.)

## Sweep (brief item 2), not fixed here
- RULING NEEDED (channel #2): `pthread_getattr_np` makes sched_getscheduler + sched_getparam per call; stock makes
  neither (reports a per-thread record). Spec §22.2 says "actual attributes".
- INFORMATIONAL (stock same): getattr_np on the initial thread reads /proc/self/maps + prlimit64;
  sysconf(_SC_NPROCESSORS_ONLN) reads /sys/devices/system/cpu/online.
- Findings posted: #4 (static program with static TLS: default thread stack reported 8 MiB + 60), #10
  (TEMP_FAILURE_RETRY defined differently in staged signal.h and unistd.h).

## State / next step
See the end of this file for the job status at hand-back.
