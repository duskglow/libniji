# MQ-OPEN-CLOEXEC-ROW: handoff

Branch `task/mq-open-cloexec-row`. Commits: 8a124d17f (first D-25.5 note), b7f10c523 (the change), then
handoff files only.

## Outcome

The brief's premise was false (challenge #9061, accepted). The reference's `mq_open` descriptors are
close-on-exec too: the kernel sets close-on-exec on every message queue descriptor (mq_overview(7)). The
only difference was libniji's extra `O_CLOEXEC` in the system-call trace. So there is no differences row
and no compat flag. COMPAT-44 was reserved and is unused; `ops` has no release command. The owner then
ruled (12-01, via the coordinator): drop the redundant flag. Done in b7f10c523:

- `crates/core/src/ipc.rs` `mq_open`: the kernel gets the caller's flags as given, on both paths.
- `crates/core/tests/oracle/posixipc_diff.c`, `== mq_open flags and modes`: a child under a seccomp filter
  that fails `mq_open` with `EXDEV` when its flags argument has `O_CLOEXEC`. Without `O_CREAT` and with
  `O_CREAT`, the open is `ok` and the descriptor is `cloexec=yes`. With `O_CLOEXEC` it is `EXDEV` (the
  control). The record `spec/behaviour/posixipc.glibc.txt` has the lines; the existing `cloexec=yes` lines
  stay as the proof that the descriptor is still close-on-exec.
- Plants `handoff/MQ-OPEN-CLOEXEC-ROW-plants.txt`: `O_CLOEXEC` added back on each path.
- D-25.5 record amended; release note `docs/release-notes.d/MQ-OPEN-CLOEXEC-ROW.md`.

## Probe lines (black box, kernel 6.8, x86-64)

Reference (glibc 2.39-0ubuntu8.9), `strace -e trace=mq_open`:

```
mq_open("mqcxN", O_RDWR|O_CREAT|O_EXCL, 0600, {...}) = 3
mq_open("mqcxN", O_RDONLY)        = 4
mq_open("mqcxN", O_RDONLY|O_CLOEXEC) = 5
create O_RDWR|O_CREAT|O_EXCL: F_GETFD=1
open O_RDONLY: F_GETFD=1
open O_RDONLY|O_CLOEXEC: F_GETFD=1
```

libniji before the change (the same binary under libniji's `ld.so`): `F_GETFD=1` on all three; the trace
showed `|O_CLOEXEC` added to the first two calls. No "libniji with the flag" line exists, since no flag
was built.

## Do not redo

Do not build a COMPAT-44 flag: on Linux it could not change anything.

## Next step

None. Proof jobs: `mq-open-cloexec-row-gate-2`, `mq-open-cloexec-row-plants` (host mei, role s2).
