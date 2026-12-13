# REVIEW-FAULT-COUNT-NOISE: independent review of the chain FAULT-COUNT-NOISE (-1 .. -5)

Reviewer with no stake in the work. Read: GOALS.md, the LOG.md tail, `ops status` / `owes` / `digest`, `ops log` of
each member, the five briefs, the four hand-off reports and leg 1's handoff on their branches, the `runs` and
`ci_trains` rows (ops.db, read-only), and the WRITERS-VERITY-4 merge on next (28951a2d7). Written 2026-12-13 ~02:40Z,
while FAULT-COUNT-NOISE-5 (sonnet) was still running.

## Verdict

The chain is not an open-ended rabbit hole now: the work is finished at `task/fault-count-noise-4` 3503f23eb (gate2
rc 0, plants2 3 of 3 caught, WINDOW-BIN-BYTES clean in release), and leg 5 is a landing leg. But **the chain's
premise was false from leg 1 onward**, and nobody re-checked it. The flake it was briefed to remove had already been
explained and fixed on next before the chain started. Four legs then fixed problems the chain made for itself. What
it adds over next (one major-fault rule for all fault series, heap_meta counted the same way, pinning, plants) is
real but small, and **no gain has been measured**. **Recommendation: continue with a named change.** Leg 5 is the last
leg, with a stop rule and one cost measurement before landing (below).

## Cost vs gain

| | |
|---|---|
| Runs | 5 (4 ended, leg 5 running): $5.56 + $5.83 + $3.89 + $3.99 = **$19.27** so far; ~6.0 agent-h ended plus leg 5 |
| Reds | 4: R1 code review (design gap: unpinned reference probes), R2 code review at the cap (branch built without next's WRITERS-VERITY-4 rule), CI red of train 1294 (the chain's probe change broke the release layout contract: 20 min, 16.8 GB), refused Bash call after the work was done (`rm -f /dev/null` in a scratch move) |
| CI | 1 train lost (1294), caused by the chain; no train saved that can be shown |
| Blocked | STARTUP-FAULT-ROWS-EXACT ($5.93) and HEAP-META-BOUNDS-EXACT ($1.83) stack on the chain and wait for it |
| Gain, landed | none |
| Gain, measured, not landed | plants on the primitive 3 -> 8 -> 11 (coverage); 0 of 400 runs dropped under load (no baseline: leg 1 measured 200 of 200 clean **unpinned** too, so no difference is shown); WINDOW-BIN-BYTES 5 -> 0 and the product-cache key are repairs of the chain's own regressions, not gains over next |
| Gain, estimated | one major-fault rule instead of WRITERS-VERITY-4's local one (principle 5); heap_meta counted through it, which HEAP-META-BOUNDS-EXACT needs once its bounds are exact (leg 1: a reclaimed neighbour page can also add a fault) |

The tripwire's "no measured gain" is correct by its definition (landed, numeric before and after). One nuance:
runs.impact is not empty. Leg 2 records a measured coverage entry, 3 -> 8 plants, and leg 4 records 5 -> 0
layout modes. The first is unlanded and the second is a self-repair, so neither changes the verdict.

## Premises that look false

1. **The chain premise, copied word for word into all five briefs:** "18 failures in gate history that happened
   in pass 2 only: hot_text 14 times, heap_meta 4 times. They look like noise in the fault count. Train 1283 is an
   example ... These spend whole CI trains."
   - Leg 1's own failure-history table (handoff/FAULT-COUNT-NOISE.md on `task/fault-count-noise`) checked every
     FAIL line of hot_text_products and heap_meta_products in the gate logs on the three build hosts. It found **one**
     fault-count noise event, train 1283. Trains 1271/1272 were the forkmt park race, already fixed by
     FORKMT-PROBE-PARKED at 12:38Z. No heap_meta failure line exists. GATE-HALF-REPEATED-TESTS' 18 counts
     "discordant results" (a later run failing after an earlier one passed), and those include developer and
     interposed-suite logs.
   - Train 1283 itself was **measured and fixed on next by WRITERS-VERITY-4**, merged at 17:41:54Z (28951a2d7):
     "page-cache eviction turns a minor fault major: 52 minor + 7 major vs 53 + 0", with runs that have a major fault
     no longer counted. FAULT-COUNT-NOISE was submitted at 17:53Z and admitted on base e7228f225 (17:32Z), which does
     not have that merge. Its brief cites WRITERS-VERITY-4 only for heap_meta.
   - "Spend whole CI trains": since 11-24, 6 of about 314 trains failed on a hot_text/heap_meta test (973, 1122,
     1167, 1271, 1272, 1283). In the 16 trains since 17:41Z the only one is 1294, which this chain caused.
   - Leg 1's agent wrote that the event was "not reproduced as a loaded flake" (200 of 200 runs clean pinned and
     unpinned), and reviewer R1 wrote "the train 1283 cause was not reproduced (0 of 400 loaded runs)". Legs 2-5
     still carried the original premise and its 200-run bar.
2. **Leg 5's brief, "NO CODE CHANGE leg ... the work is complete":** at 01:57Z note #12174 changed this ("this leg
   may not be no-change ... add the header to the key inputs"). Leg 4 had already keyed the product cache on
   `fault_count.h` (3503f23eb, 00:37Z, `FAULT_COUNT_H` next to `PAGE_FAULTS` in xtask/src/so_cache.rs), and the
   note does not mention it. What may still be needed: the branch is 135 commits behind next, and next's so_cache.rs
   now also lists `PAGE_FAULTS` in a probe list (around line 283). After the merge, the header belongs there too.
   That is a small merge item, not new work. Leg 5 should not redo the key.

## Processes due for a rethink

1. **Continuation briefs copy the original `Premise:` line unchanged** (legs 2-5 are identical to leg 1's), even
   after a leg's evidence contradicts it. The chain's direction never moved off "remove the flake", though by leg 1
   the honest frame was "unify the major-fault rule next already has". Proposed change: a continuation brief
   restates its premise from the last hand-back (or carries a "premise re-checked: yes/no, by whom" line). A
   continuation of a leg that reported its premise unreproduced needs a coordinator yes before admission.
2. **"The branch conflicts with next" is only a NOTE.** handback-check printed it for leg 1 (18:57Z) and leg 2
   (21:09Z). The conflict was with WRITERS-VERITY-4's rule in the same harness and the same test file. Nobody acted
   until reviewer R2 blocked on it, which cost leg 3 (the design merge) and the R2 round. Proposed change: when the
   conflict is in a file the story changes, the hand-back is red until next is merged, or at least the code review
   runs on the merged tree. The dispatcher could also tell an admitted story when a merge into next touches its
   files.
3. **A refusal red after finished, verified work starts a full continuation.** Leg 4 had gate2, plants2 and
   release2 green on 3503f23eb. One refused scratch command made it red, and leg 5 is a 120-call leg whose brief
   says "hand back that head with the same report". Proposed change: when every named job is rc 0 on the head and
   the refused command touched nothing in the tree, the dispatcher verifies and goes on to review/CI, with the
   refusal logged INFORMATIONAL. A new leg should not be needed.
4. **The fault probe is both a measuring instrument and a layout input.** The build traces page_faults.c's modes,
   so changing how it reports changed libniji's traced start-up set (red 3, train 1294). WRITERS-VERITY-4 hit the
   same constraint and worked around it by changing only the relay. Owe #607 (a per-story check of each mode's
   traced set against the merge base) is the right check and should be done. The design fix is to trace the layout
   from programs the harness does not also measure with, so a harness change cannot move the layout. That is worth
   a planning row for the layout owner.
5. **The chain adds a cost every gate pays, and nobody has measured it.** Each fault series now maps and mlocks
   every file range the warm-up run maps (R1 note: one build host's debug libc.so.6 is 19 MB). The reference-series check also
   calls posix_fadvise DONTNEED on host files before each counted run (R2 note). This runs in every hot_text and
   heap_meta series, in both passes, in every gate. Meanwhile E1's target is halving gate time and the story-gate
   median is +82% over its anchor. Principle 3 says a cost every gate pays is measured first. No leg measured it,
   and the benefit of pinning over WRITERS-VERITY-4's rule is not measured either (0 events with or without pins).
   One thing pinning does buy: it keeps major-fault drops under the new cap (RUNS extra runs, against
   WRITERS-VERITY-4's 4*RUNS attempts).

## Recommendation

Continue with named changes, and make leg 5 the last leg:

- Leg 5 merges next, keeps 3503f23eb's key (and adds the header to next's probe list if the merge needs it), runs
  gate and plants, and hands back. No further legs. If leg 5 goes red for anything other than a one-line fix in its
  own change, stop the chain. HEAP-META-BOUNDS-EXACT is then re-briefed on next, running heap_meta through the
  major-fault rule next already has (WRITERS-VERITY-4's handoff names this follow-up), and STARTUP-FAULT-ROWS-EXACT
  is re-based on next.
- Before it lands: on one host, take one gate on next and one on the head, and compare niji-products::image
  (hot_text_products, heap_meta_products) test-s and CPU-s. If pinning costs gate time that can be measured, keep
  the one major-fault rule and drop or narrow the pinning (for example, pin only what the counted program maps from
  the build tree, not host files). Its benefit has not been shown.
- Write the hand-back's impact honestly: kind `none` or `coverage` for the flake rate, because nothing shows a
  change in it.
