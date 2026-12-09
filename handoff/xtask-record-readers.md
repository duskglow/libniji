# XTASK-RECORD-READERS: handoff (leg 2)

Branch `task/xtask-record-readers` (from origin/next e0eb6cee9), head 747f9c5f3. Role keke:~/w/n1 (sync with
`bash ~/src/liella-ops/tools/sync_role.sh --story XTASK-RECORD-READERS --base origin/next <worktree> keke n1`).
Decision D-X.209 (records/decisions/D-X/D-X.209.toml).

## What the change does (xtask/src/affected.rs)
- A change under `records/` (or a view input) no longer selects `cargo test -p xtask`. It selects `cargo xtask static`
  plus the xtask tests that read records/, found by a scan at selection time (`record_readers`, `RecordReaders`;
  the doc comment says what the scan reads, what it cannot see and how that is covered).
- Narrowed only while nothing else selects the whole xtask suite (an xtask/ source in the change keeps the whole
  suite: test `a_record_beside_xtask_code_keeps_the_whole_xtask_suite`).
- `--list` prints each filter / integration target with its reason.

## Decisions in force
- Coordinator #9803 (answer to this story's challenge): these 7 plants run with `--timeout 1200`. The plants tool
  rebuilds products traced for every `cargo xtask affected ... --run` plant, which is its own story,
  PLANTS-NO-PRODUCTS-REBUILD. Keep both directions of condition 2; no `--only`.
- The new code spells the quote as `QUOTE` / `'\u{22}'`: the unsafe audit's `strip` has no char literals, and a
  `'"'` or `b'"'` flips its view of the file (this made gates 1 and 2 red on unsafe-audit).

## Jobs (keke ~/logs)
- `xtask-record-readers-gate` (ad85f3e1a), `-gate-2` (5baff856a): red on unsafe-audit only; gate-2 passed 802 tests in 10 suites.
- `xtask-record-readers-plants`, `-plants-2`: baseline killed at 600 s (superseded by #9803).
- `xtask-record-readers-replays` rc 0: the three record-only gates went from "xtask unit tests (cargo test -p xtask)"
  to 19 unit filters + `--test affected_mode`; the rest of each selection is the same.
- `xtask-record-readers-timing` (keke, one build): whole unit 1184.6 s (757 tests) vs narrowed 84.8 s (96 tests);
  whole integration 116.8 s vs `--test affected_mode` 3.0 s.
- Final head 747f9c5f3: `xtask-record-readers-gate-3`, `xtask-record-readers-plants-3`
  (`--copies 1 --timeout 1200`, dir /dev/shm/claude/XTASK-RECORD-READERS/plants-4).

## Status at hand-back
Gate-3 green on 747f9c5f3 (802 tests, static ok). Plants-3 was still running (products built; baseline next).

## Exact next step
Precheck was RED on head at hand-back (log ~/logs/xtask-record-readers-hbc-pre-f524a4977-1.log): the 16:49 sync
carried an uncommitted handoff draft (code = 747f9c5f3; f524a4977 adds handoff files only), and no job has a
~/logs/.tested record because jobrun takes the role from a `w/<role>` path in the command and none named one.
1. Read `xtask-record-readers-plants-3` (`~/bin/jobwait xtask-record-readers-plants-3`): 7/7 caught expected.
2. Once it ends, sync f524a4977 (clean worktree), then rerun the gate with the role in the command line:
   `jobrun xtask-record-readers-gate-4 gate -- bash -c 'cd ~/w/n1 && cargo xtask affected --run --base origin/next'`.
3. `ops handback-check XTASK-RECORD-READERS --head <head> --jobs <gate-4>,xtask-record-readers-plants-3,...`;
   green makes this COMPLETE. (Plants-3 tested the same code; if the dispatcher wants a .tested record for it, rerun
   it the same way with `--timeout 1200`.)

## Owed after landing
Ruling #9761: xtask step seconds on the next 10 record-only gates, before (this record's median per host) vs after.
