# MQ-OPEN-CLOEXEC-ROW-2: handoff

Branch `task/mq-open-cloexec-row-2`, stacked on `task/mq-open-cloexec-row` (head 2df94f0fa), based on
`next` faad8ee91. This leg adds handoff files only; the change is the first run's (see
`handoff/MQ-OPEN-CLOEXEC-ROW.md`).

## Decisions in force

- Owner 12-01 (#9061): the brief's premise was false. Linux sets close-on-exec on every message queue
  descriptor (mq_overview(7)), under the reference too, so there is no differences row and no compat
  flag. libniji's redundant `O_CLOEXEC` is dropped: `mq_open` passes the caller's flags unchanged
  (`crates/core/src/ipc.rs`, b7f10c523). Recorded in D-25.5.
- COMPAT-44 (reserved for the first run) is unused.

## This leg

- Step 0 on the inherited head, role keke n1: `cargo xtask clippy` rc 0 and `cargo xtask static` rc 0.
  (Clippy prints the MSRV warning about `clippy.toml` vs `Cargo.toml` that is already on `next`; not this change.)
- The last run's refusal was its own sudo probe (no job failed); nothing to fix.
- Proof jobs on this tree, keke role n1:
  - `mq-open-cloexec-row-2-gate` (direct tier) rc 0; `posixipc_equals_the_reference` PASS (ran, 17.8 s).
  - `mq-open-cloexec-row-2-plants-2` (`handoff/MQ-OPEN-CLOEXEC-ROW-plants.txt`): 2 CAUGHT, 0 SURVIVED,
    both by `posixipc_equals_the_reference` with the expected `EXDEV` lines.
- Superseded: `mq-open-cloexec-row-2-plants` (rc 2, baseline failed, no plant applied). Cause: with
  `--dir` under `/dev/shm` the warm copy lives in `/dev/shm`, and `posixipc_run.sh` mounts a fresh tmpfs over
  `/dev/shm` in its private mount namespace, so `posixipc_diff_host` is "not found". Rerun with `--dir` and
  `--warm` on the role's disk (`/mnt/nvme/claude/MQ-OPEN-CLOEXEC-ROW-2/plants-2`,
  `/mnt/nvme/claude/plants-warm-nodevshm/n1`; ram-sweep does not reach them). Flagged #9068: any plant
  running that test on a Zen 1 host needs a tree outside `/dev/shm`.

## Do not redo

No COMPAT-44 flag and no differences row: on Linux they could not change anything.

## Next step

None: land.
