# RELEASE-SNAPSHOT-1209C-2: land snapshot 2026-12-09.2's records (merge conflict resolved)

Branch `task/release-snapshot-1209c-2`, code head `45b6533a2` (merge of origin/next 47b00a3c1 into 1209C's
05b3c41d6); later commits only add handoff/ files. The snapshot itself is unchanged: `SNAPSHOT-READY
e0eb6cee94f1cbf8c6baef1532e2649fce2d91b6`, serial 2026-12-09.2, every result in handoff/RELEASE-SNAPSHOT-1209C.md.

## What this run did
- Step 0 on the inherited head 05b3c41d6 (mei ~/w/s3): `cargo xtask clippy` rc 0, `cargo xtask static` rc 0.
- The train's CI CONFLICT: RELEASE-SNAPSHOT-1209B landed on next with A-53..A-58 and the 12-08.2 release notes
  (cce9aa8d8) while this branch added A-59..A-61 and the same 12-08.2 notes (78e29f526) plus the 12-09.1 notes
  (434900ce4), both at the same place.
  - tools/snapshot/allowed.toml: next's A-53..A-58, then this branch's A-59..A-61, each entry unchanged; 61 entries,
    61 unique ids, parses as TOML; the diff against origin/next is exactly the three appended entries.
  - docs/RELEASE-NOTES.md: this branch's copy, which against origin/next is one hunk: the newest-list pointer
    (12-08.2 -> 12-09.1) and the 12-09.1 section added above 12-08.2.
- Gate on the final head: mei ~/w/s3, label `release-snapshot-1209c-2-gate` (affected --run).

## Decisions in force
- Ruling #9718: x87 hyperbolic lines are judged against the exact value; distance to stock is information.
- The A-ids follow the order they were taken: A-53..A-58 (1209B), A-59..A-61 (1209C).

## Not to redo
The snapshot, its probes, staging and records (1209C's handoff); the merge above.

## Next step
None for this story beyond landing. Next snapshot: next free A-id A-62 (check every release-snapshot branch);
add the snapshot-2026-12-09.2 release notes once it is published: the fragments present at e0eb6cee9 and not
yet in RELEASE-NOTES.md are BENCH-COMPARE-LIBC and LIBM-LD-HEADS-ON-CORES (STDIO-PERF-FOLLOWUPS and
SYSCALL-WRAPPER-PLAIN-PATH landed after it). The merge left exactly these four fragments; none that the 12-09.1
section consumed came back.
