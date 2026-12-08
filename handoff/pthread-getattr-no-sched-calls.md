# PTHREAD-GETATTR-NO-SCHED-CALLS: handoff

Branch `task/pthread-getattr-no-sched-calls` (base origin/next 6511539698). Role mei:~/w/s4.

## What changed (D-22.35, records/decisions/D-22/D-22.35.toml)
- `pthread_getattr_np` reads the thread's scheduling record (descriptor `sched_policy`, `sched_prio`)
  and makes no `sched_getscheduler`/`sched_getparam` call; it reports `PTHREAD_EXPLICIT_SCHED` for a
  thread created with it (new flag `DESC_SCHED_EXPLICIT`; the start handshake uses that flag now,
  `sched_policy` no longer holds policy + 1).
- Record: explicit attribute at creation (known), else a copy of the creator's record and its
  `DESC_POLICY_KNOWN`/`DESC_PRIO_KNOWN` bits; successful `pthread_setschedparam` (policy as passed,
  `SCHED_RESET_ON_FORK` kept) and `pthread_setschedprio` update it; `pthread_getschedparam` asks the
  kernel only for an unknown part, once. One lock (`SCHED` in boundary pthread.rs).
- The attribute object's policy is the high half of word 0 (a whole int; it was a byte).

## Reference behaviour (black-box, strace + values, static and dynamic glibc on the build host)
- getattr_np: only sched_getaffinity among sched calls; reports the record, 0/0 while unknown
  (`chrt -b 0 ./prog`: getattr says SCHED_OTHER until getschedparam learned BATCH).
- getschedparam: queries the unknown part(s) once (after setschedprio only sched_getscheduler).
- Not tracked: libc sched_setscheduler/sched_setparam, raw syscalls (stale record); failed setters
  leave the record. Inherit copies the creator's record (known or not).

## Proof
- conformance/c/sched_record.h (s22_sched_record static, s22_sched_record_dyn reference + libniji),
  wired in s22_2_c_4; passes on the reference static and dynamic.
- Plants: handoff/PTHREAD-GETATTR-NO-SCHED-CALLS-plants.txt (5 CAUGHT, 1 WARN-NO-MSG caught by s22_more).

## Open / not done
- Priorities other than 0 were not probed (no CAP_SYS_NICE / RLIMIT_RTPRIO on the build hosts);
  fork with SCHED_RESET_ON_FORK not probed.
- Do not redo: the probes (scratch gs.c, gs2.c) are summarised above.
