# REVIEW-HEAP-ADDRSPACE-RECHECK: is chain HEAP-ADDRSPACE-RECHECK a rabbit hole?

This is an independent review, 2026-12-11, written about 18:00Z to 18:40Z. The rabbit-hole tripwire (5 stories) triggered it. Evidence:
- the ops run records (runs.impact, cost, calls) and each member's story log, brief and hand-off report;
- code review CR-HEAP-ADDRSPACE-RECHECK-4-R1;
- the coordinator log;
- git on origin/next 3a05e4b2b and origin/task/heap-addrspace-recheck-4 56a75dd0e.

**Verdict.** The chain is not a rabbit hole in the narrow sense: it has a measured gain and a working cold path. It is
the fourth wave of a theme that has cost much more than its user-visible value. It also re-opened a closed decision
without saying so, and so it has not yet measured the number that closed that decision. **Recommendation: continue,
with a named change.** HEAP-ADDRSPACE-RECHECK-5 becomes a fixed-scope fix-and-land leg. The structural follow-up
proposed in its brief is left out. A stop rule ends the #21 heap line after it (last section).

## What the chain is

The chain is GitHub issue #21 (malloc address space), re-measured on next after the heap series. The remaining
allocator gap is the cross-class refill. Freed blocks of classes 144/160 are never offered to a 120-byte request.
The chain fixes it with a spill (D-3.34): when a class would map a new slab, it first takes a written free block from
one of the two classes above.

| member | wall time (Z) | cost | calls | what it did | how it ended |
|---|---|---|---|---|---|
| -1 | 07:31-08:37 | $2.73 | 76 | probe re-run (dynamic and static, a later glibc beside it); every gap accounted mapping by mapping; outgrown-realloc part found already fixed | INCOMPLETE by design (no code) |
| -2 | 08:40-11:58 | $5.00 | 109 | spill built: refill and realloc -6400 KiB | red: plants ran on content other than the head (an untested fix was pushed after the jobs) |
| -3 (2 legs) | 12:12-15:39 | $5.92 | 155 | start-up printf +115 instr from the spill on refill; ruling #11001: every start-up row +0; spill moved to a cold path behind a hint | red: plants job rc 2 (the plants file had ` \| ` inside a replacement, the field separator) |
| -4 | 15:57-17:48 | $3.63 | 96 | the hint lost reuse (refill 35140); two-pass spill fixes it: refill 31044, realloc 33096; printf -6, other rows +0, cbench_malloc +0 | red: code review, 1 blocking: the record says "two passes always suffice"; the reviewer shows a reachable state where it does not |
| -5 | queued | - | - | brief: make a list invariant hold instead of the fixed pass count | - |

Total: 4 runs, 5 legs, $17.28, 436 calls, about 9.7 agent-hours. About 2 h of that was waiting for a build slot: a CI
hold left the first build queued for 52 min, and a saturated build host held a 1-minute test for 65 min. Both were
flagged at the time (#10776, #10833).

Of the three reds counted as failures, **two are hand-back mechanics**: plants on stale content, and a plants-file
separator. One is substantive: the code review. The substantive finding is real. It is the same failure leg 4 was
sent to fix (the hint cleared while freed blocks sit above), fixed one slab deep only.

## Premises that look false

1. **The tripwire: "no measured gain in runs.impact".** runs.impact holds three measured size gains, all in the good
   direction:
   - -2: refill 39236 -> 32836 KiB;
   - -3: printf over base +115 -> +57;
   - -4: refill 35140 -> 31044 KiB, and the need under RLIMIT_AS 34888 -> 33096 KiB.

   The tripwire leaves them out because every member is "superseded" by a continuation stacked on it (rule #10281:
   a branch that never lands reports no gain). As a rule that is defensible: none of it has landed. As a message it is
   wrong. The gain is measured and is waiting on the branch -5 inherits. Against next (leg 1, same Skylake-SP host,
   heap over start of main, KiB):

   | step | next | -4 head | glibc 2.41 | gap to glibc before -> after |
   |---|---|---|---|---|
   | refill | 39236 | 31044 | 29568 | +9668 -> +1476 |
   | realloc | 41288 | 33096 | 28052 | +13236 -> +5044 |

   This is virtual address space only. On these steps libniji's RSS is 3-5 MiB, against glibc's 31 MiB (the probe
   never writes its blocks, and libniji's metadata is out of band). The gain matters to a process under RLIMIT_AS or
   `ulimit -v`, and to nothing else that has been measured.

2. **The chain re-opened a closed decision as if it were open.** -2's brief (coordinator rulings #10780/#10781) says
   to "prototype the spill per ruling #7493". The coordinator log closed #7493 on 11-22 (21:23Z, #7711). Its
   prototype saved 6400 KiB of need but cost +318 instructions per spilled malloc and +9% on lifo_batch64, and
   `find` gained nothing. The brief does not say this. -1's handoff also lists #7493 as in force ("prototype first,
   measure the per-spilled-malloc slow-path cost").

   The new design does fix the bench cost: lifo_batch64 is +0, because the decision sits only where a new slab would
   be mapped. **But the per-spilled-malloc cost was asked for in -2's brief and has not been measured in four legs.**
   -4's handoff: "Not measured: the cost of one spilled malloc (no cbench row spills)". No real program has been
   measured either. `find`, the one real consumer of #21 found so far, gained 0 from nearby-size reuse (HEAP-SPILL-COLD,
   11-21: its gap is size-class rounding). The decision that closed the spill was made on exactly these two numbers.
   Re-opening it without them is the gap.

3. **-5's `Premise:` line is stale and garbled.**
   - It still leads with "start of main 12,768 KiB VmSize vs glibc's 4,112". Leg 1 re-measured that row (9408 vs
     4052 dynamic) and found it is image size, not the allocator. Ruling #10781 moved it out of scope (STATIC-LINK-PULL
     owns it).
   - Each number carries the marker "(to recheck on current next)" four times. The tool that drafts a continuation
     marks the numbers in the text it inherits, and that text is already marked, so each leg adds another copy.

4. **-5's "Why it keeps going red"** names one shared cause: "a reuse invariant kept by a fixed pass count". That is
   the cause of the one substantive red. The other two failure reds were mechanics, and leg 1 was INCOMPLETE by
   design. The cost driver across legs was a different one: each change to the refill path had to be measured again
   against the start-up rows (+115, then +57, then -6).

5. **-4's record and comments** (D-3.34, the spill doc comment, the test comment, the handoff: "two passes always
   suffice") state a guarantee the code does not hold. The code review caught it. It is listed here only so that
   whichever path is chosen also corrects the record.

## Processes due for a rethink

- **Closed decisions are not carried into briefs.** A ruling number was cited without its status or its closing
  numbers. Proposed rule: a brief that re-opens a closed decision says so in its `Premise:` line and makes the numbers
  that closed it the bar. Here that would have been "per spilled malloc <= X instructions, lifo_batch64 +0, one real
  workload measured". (E5, E6)
- **Continuation marking is not idempotent.** The marker grows by one copy per leg, and the stale premise carries
  forward verbatim. Mark only unmarked numbers, and let a continuation take its premise from the last hand-off's
  re-measured numbers, not the original brief. (E7)
- **Tripwire wording for stacked chains.** "No measured gain" and "measured, not landed (N entries on superseded
  members)" are different situations, and the reviewer has to tell them apart. The tripwire should say which one
  it is. (E4)
- **Plants file: check the field count when the file is read.** A replacement containing ` | ` splits the line into
  the wrong fields. The rule is documented (docs/plants.md: use the perl form and `\|`), but it surfaced only as a
  failed plants job and a red. A parse-time check (wrong field count, or a field that does not fit its form) would
  turn this into a message before any build. Not checked here: how long plants3 ran before it failed.
- **Stacked legs on a file that is moving.** The chain's merge base is 0fff1f95a, 263 commits behind next.
  -4's branch conflicts with next in `crates/rt/src/heap.rs`: the allocation-token change (020aed4a4, 61d20f889) went
  in since then, and ALLOC-TOKEN-BOUNDARY and HEAP-LARGE-MODE-2 are still changing the same file. Every start-up
  number in the chain was measured against the old merge base. The train will judge it against next.

## Cost vs gain

- **This chain:** $17.28, 9.7 agent-hours, 5 legs. Gain: **measured, not landed**. On issue #21's probe, refill and
  realloc are each 8192 KiB lower than next (21% and 20%). Start-up: printf -6 instructions, other rows +0.
  cbench_malloc +0. **Unmeasured:** the cost of one spilled malloc, and any program other than the probe.
- **The theme** (the #21 heap line since 11-17): HEAP-ADDRESS-SPACE x10, HEAP-SPILL-COLD x3, HEAP-SECOND-NODE-MAP,
  HEAP-FIND-DEPTH-NEED x3, HEAP-TEST-NODE-PIN x2, HEAP-CLASS-SPACING and this chain. Together: about 24 runs, $111 and
  52 agent-hours.
  - It has landed a large real gain: the probe's peak growth went from 67652 to 34888 KiB in HEAP-ADDRESS-SPACE, and
    the early ENOMEM was fixed.
  - What is left is small: refill +1.5 MiB and realloc +5 MiB of virtual space over glibc, with RSS about 10 times
    lower than glibc's.
  - The issue's largest remaining row (start of main) is image size, outside the allocator.
  - The owner said on 11-21 that #21's `find` side "feels like a historical issue", and Yohane rated #21 low
    priority.

## Recommendation: continue with a named change, then stop the #21 heap line

-5 as briefed sets out to fix the cause the reviewer named: a slab with nothing written free can head the partial
list. That fix moves `reuse_partial`'s list order, which every program's own-class reuse goes through. The start-up
rows moved twice already when this area changed. A change to it should be judged on its own measured merit, not
inside a chain whose only measured beneficiary is a synthetic probe.

This keeps the known gap documented rather than fixing its shared cause, which is a local choice under principle 5.
The reason: the gap costs only reuse (the class maps a new slab, which is next's behaviour today), never
correctness. Its proper fix belongs to the per-class reuse path, so it should be judged there.

Proposed scope for -5, frozen, S-size:
1. Merge next first: the heap.rs conflict and the allocation token. Then re-measure the start-up pair and
   cbench_malloc against next.
2. Take the reviewer's second option: narrow D-3.34, the spill doc comment, the test comment and the handoff to what
   holds. Record the remaining state (a reuse_partial-listed slab at the head with a written-free slab behind it) as a
   known gap. Fix the plants file's `msg:` for no-partial-gate.
3. Measure the cost of one spilled malloc: the closing number of #7493. Report it beside the cost of the new-slab
   path it replaces.
4. Gate, plants, counts; land.

Stop rule: if -5 goes red for any substantive reason, hand back DO NOT LAND with the numbers. Then answer #21 from the
probe table and stop. The partial-list head invariant goes to its own story only if a workload other than #21's
probe shows a gain from it.
