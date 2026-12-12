# TRUST-VERDICT-2 (review round 1 fixes for TRUST-VERDICT)

Branch task/trust-verdict-2 (on task/trust-verdict). Plants: `handoff/TRUST-VERDICT-2-plants.txt` (5).

## Done
- Blocking 1: `niji_ld::trust::object_trusted` (regular, root, no group/other write, no size bound) now checks the execstack object in `exec_stack.rs::listed`; `file_trusted` (verdict ExecList, 1 MiB) is for fragments only. `exec_stack_allowlist_accepts` adds a 2 MiB listed object.
- Blocking 2: `open_trusted` opens with O_NONBLOCK | O_NOCTTY; unit test `trusted::tests::open_refuses_without_waiting` (FIFO, directory, device, empty, 0666, ordinary file). Run with `--features ld` (the module is feature-gated).
- Doc of `Opened::Absent` now names the empty file.

## Decisions in force
D-X.254 and owner R1-R6 as before. Fragments over 1 MiB are still ignored (intended); objects have no bound.

## Not done (review notes, non-blocking)
Duplicate S_IF* constants in niji_ld::trust; `file_trusted` builds `secure: true` to mean root-only; static check name-matching bypass; story ids in trusted.rs comments; handoff/trust-verdict.md names the old decision file path (the record is records/decisions/D-X/D-X.254.toml).

## Next
Read gate and plants results (labels trust-verdict-2-gate, trust-verdict-2-plants2; both green); fix any survivor.
The open-nonblock plant hangs by design (caught by the timeout).
