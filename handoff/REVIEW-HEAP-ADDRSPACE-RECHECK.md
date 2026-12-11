# REVIEW-HEAP-ADDRSPACE-RECHECK: handoff

Branch `task/review-heap-addrspace-recheck`, from origin/next. Kind: planning. No code changed. The review itself:
`plan/reviews/REVIEW-HEAP-ADDRSPACE-RECHECK.md`. Role keke `~/w/n1`, unused: there were no jobs.

## Findings (detail in the review)

- Verdict: continue with a named change. HEAP-ADDRSPACE-RECHECK-5 becomes a fixed-scope fix-and-land leg:
  1. merge next first (heap.rs conflicts with the allocation-token change);
  2. narrow the D-3.34 and doc claims, using the reviewer's second option;
  3. measure the cost of one spilled malloc;
  4. gate, plants, counts; land.

  The partial-list head invariant goes to its own story, and only on a real workload's measured gain. Stop rule:
  a substantive red on -5 means DO NOT LAND, answer #21 from the table, and stop the heap line.
- The gain is measured, not landed: on #21's probe, refill 39236 -> 31044 KiB and realloc 41288 -> 33096 KiB (mei).
  The tripwire leaves it out because every member is superseded (#10281).
- Spill ruling #7493 was closed on 11-22 (LOG 21:23Z, #7711: +318 instr per spilled malloc, lifo_batch64 +9%,
  `find` gains nothing). -2's brief re-opened it as an open ruling, and the per-spill cost has not been measured in
  four legs.
- Of the three failure reds, two were hand-back mechanics (plants on stale content; ` | ` in the plants file).
- -5's Premise is stale: the start row is image size, out of scope per #10781. The recheck marker is repeated 4x
  (tools/draft_continuation.py marks numbers that are already marked).
- Theme cost (the #21 heap line since 11-17): about 24 runs, $111, 52 agent-hours.

Flag #11170 (challenge) was sent to the coordinator at 18:02Z with the main points, before -5 is admitted. Answer
(coordinator note 18:05Z): the owner accepted the fixed-scope recommendation for -5. Still open: whether the #21
heap line stops after -5 (the RULING NEEDED).

## Not to redo

The numbers come from ops.db (runs, read-only), `ops log` for each member, the members' briefs, the reports on
their branches, CR-HEAP-ADDRSPACE-RECHECK-4-R1 and LOG.md. A `git merge-tree` of origin/next 3a05e4b2b and
origin/task/heap-addrspace-recheck-4 56a75dd0e conflicts in crates/rt/src/heap.rs.

## Exact next step

For the coordinator: amend the -5 draft to the accepted fixed scope (or tell it by `ops tell`), and put the ruling
on stopping #21's heap line to the owner.
