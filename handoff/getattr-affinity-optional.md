# GETATTR-AFFINITY-OPTIONAL (libniji#44 item 1)

Branch `task/getattr-affinity-optional`, role n3 on keke. Gate and plants (labels -gate-2, -plants-2) run on the
hand-back head; the first runs on 5b31b142f were green but precede the report commit (superseded).

## What changed
- `crates/boundary/src/pthread.rs` `getattr_np`: `sched_getaffinity` answering `ENOSYS` leaves the attribute's
  affinity unset (as on a fresh attribute object) and the call returns 0; every other error is returned as before.
- D-22.40 records the rule, the reference probe and the errors that still fail the call.
- Tests: `conformance/c/affinity_sandbox.h`, run by `s22_getattr_affinity` (static) and `s22_getattr_affinity_dyn`
  (dynamic, reference and libniji), wired in `s22_threads_clauses::s22_2_c_4`. A forked child per error: ENOSYS
  gives 0, the main thread's stack/guard/detach equal the unfiltered call, a new thread's size/guard equal an
  unfiltered thread's, a local lies in the reported stack, the affinity reads as on a fresh attr; EPERM is returned
  for both threads.
- Plant `enosys-fails-again` (handoff/GETATTR-AFFINITY-OPTIONAL-plants.txt).

## Decisions in force
- Coordinator ruling #13114: match the reference exactly. Black-box probe (glibc 2.39, keke, static and dynamic,
  SECCOMP_RET_ERRNO on sched_getaffinity, main and new thread): ENOSYS gives 0 + unset affinity; EPERM, EINVAL,
  EACCES, EFAULT, ESRCH, ENOMEM are returned. The brief's "any error gives 0" would be a difference; not done.
  Probe source: keke:~/work/GETATTR-AFFINITY-OPTIONAL/probe.c.

## Open / not to redo
- Widening to EPERM is a separate story, only if a real sandbox needs it (differences row + COMPAT flag then).
- Generated views (plan/07-decisions, docs/codemap) are train-owned; not regenerated in the tree.

## Next step
None for this story: land after the gate and plants.
