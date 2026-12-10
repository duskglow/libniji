# REVIEW-PRODUCTS-AREA-BINARIES: is the products area-binaries chain a rabbit hole?

Independent review, 2026-12-10, on the rabbit-hole tripwire ($25.16 >= $20). No code changes.

Chain: PRODUCTS-AREA-BINARIES (leg 1, text area), -2 (legs 2-3, math and system areas, merged with next under
ruling #10350), -3 (leg 4, image area; handed back COMPLETE and verified, queued for CI at 23:06Z). Its predecessor
theme is PRODUCTS-ONE-BINARY (-1..-3, evidence only, closed into this chain by owner ruling #10119). Backlog #169:
"owner wants the binary count down".

## Verdict

Not a rabbit hole in the sense of cost growing without gain: the work moved forward every run (73 -> 54 -> 31 -> 26
products test binaries, every leg gated and planted green, no failure red) and one leg remains. It is a chain whose
**stated gain was ten times larger than what it delivers**, and whose numbers were never re-anchored when that became
visible. Recommendation: **continue with a named change**: let -3 land, run leg 5 as the last run with its scope
frozen and the gain restated in deterministic measures; do not start further products-build-cost work on the old
figures.

## Premise check (the tripwire's numbers)

* Runs, legs, hours: correct. Run 1 13:58-17:19Z, run 2 18:02-21:20Z, run 3 21:51-23:06Z = 7.9 agent-hours, 5 legs
  (run 2 refreshed twice), 2 continuations. The two reds are `verify: incomplete` on INCOMPLETE leg hand-backs whose
  named jobs were all rc 0; neither is a failure.
* The theme is larger than the chain: PRODUCTS-ONE-BINARY spent about 3.1 more agent-hours (03:38-06:19Z, 06:50-07:00Z,
  07:31-07:46Z) on the same backlog item. Theme total about 11 agent-hours, nothing landed yet.
* "4 measured gains": they are measured, but in cargo `--timings` unit-seconds, which are wall time per compile unit
  and move with host load. The same scenario on the same host and tree differed by 55% between two runs (library
  edit, before: 26.7 vs 41.5 unit-s). The tripwire's largest gain (cold 352.3 -> 110.7 unit-s) is real in CPU terms;
  its wall counterpart is 204/218 -> 184/167 s (about -15%).

## Premises that look false

1. **The brief's gain figures were projections recorded as measurements.** PRODUCTS-AREA-BINARIES' `Premise:` says the
   area form "measured: ... helper edit 182 -> ~20 unit-s, library change ~335 -> ~20 unit-s, cold build ~240 -> ~20
   unit-s". PRODUCTS-ONE-BINARY-2's own hand-back says "six areas **would** cut an oracle.rs edit 182 -> ~20 unit-s
   and a lib change ~335 -> ~20 unit-s"; its only measured impacts are the one-file edit costs (1.9 -> 3.1 / 5.3 s).
   The ruling item for #10119 then called the projection "measured area form", and the brief copied it. The owner
   accepted #10119 ("invest a little to get a lot back") on those figures.
2. **The measured result is an order of magnitude smaller.** Leg 1 (first leg's host, loaded by its own gate and
   plants): library edit 335 -> 287 unit-s, helper 272 -> 203, cold 331 -> 259, one-file +2.6 unit-s. Leg 4's same-host
   recheck on current next (flag #10424; host at load ~17 on 12 CPUs; next c9e8c8171 vs the branch with 4 areas):

   | scenario | next (73 targets, opt-level 2) | branch (4 areas + 21 targets, opt-level 0) |
   |---|---|---|
   | cold | 419 / 352 unit-s, 204 / 218 s wall | 111 / 111 unit-s, 184 / 167 s wall |
   | `crates/core/src/lib.rs` edit | 26.7 / 41.5 unit-s, 22.4 / 23.4 s wall | 12.3 / 22.3 unit-s, 18.3 / 24.4 s wall |
   | `support/oracle.rs` edit | 23.8 / 23.1 unit-s, 3.4 / 3.3 s wall | 9.9 / 16.4 unit-s, 2.6 / 3.2 s wall |
   | one products file edit | 0.2-0.5 unit-s, 0.6-1.0 s wall | 0.7-1.3 unit-s, 1.2-1.8 s wall |

   So: CPU in products units about halves (cold -70%); wall gains about 35 s on a cold build, none shown on a
   library edit, and every one-file products edit pays +0.4 to +1.0 s. The "library ~335 -> ~20" premise does not
   hold: the whole products-unit cost of a library edit on next is 27-42 unit-s here.
3. **The two "before" baselines disagree by 8-20x and nobody explained why.** Library edit before: 335 unit-s and 454 s
   wall (leg 1, next f05720426, first host) vs 26.7-41.5 unit-s and 22-23 s wall (leg 4, next c9e8c8171, second host).
   Host speed and load alone are unlikely to explain 20x in wall. Either next changed what a library edit rebuilds, or
   the leg 1 host was saturated; either way the chain's own net table cannot be read across legs. This is unexplained,
   not a defect found.
4. **"Keep next green at every push" and "plan the moves in legs" did not mean landing legs.** The brief asked for
   legs with next green, but legs 1-3 handed back INCOMPLETE, which never goes to CI, so four legs piled up on one
   branch, needed a merge with next (ruling #10350) and now land together. Each of legs 1-3 was gated and planted
   green and could have landed on its own.

## Processes due for a rethink

1. **Build-time claims in unit-seconds on loaded hosts (E1, E3).** The project rule for performance claims is
   deterministic counters. Build-cost stories use cargo `--timings` wall per unit on shared hosts at load 17/12, and
   `runs.impact` records them as measured gains; run-to-run spread is 55%. Better: CPU time from rusage (user+sys of
   the rustc processes), unit counts, and bytes written to the target directory, all of which are near-deterministic
   and need no quiet host. Wall only on a booked quiet host, or labelled noisy.
2. **Estimates promoted to facts across the ruling path (E7).** A hand-back's "would cut ~X" became "measured" in the
   ruling item and then in the brief's `Premise:`. A ruling item that carries numbers should keep the
   measured/estimated label from the report json (`"measured": true|false`), and a brief built on a ruling should
   quote the label.
3. **Continuation briefs double their recheck markers (tooling defect, E7).** `tools/draft_continuation.py`
   `mark_numbers` is not idempotent: each generation adds another "(to recheck on current next)" after every number
   already marked. PRODUCTS-AREA-BINARIES-3's `Premise:` carries each mark twice, and STATIC-MALLOC-REALLOC-KEY-3 has
   the same. It also marks the parent hand-back's fresh counts ("54 -> 31 products binaries"), which are the run's
   own results, not stale figures. Fix: skip a number already followed by the marker; mark only text inherited from
   the original brief.
4. **Legged L stories hand back INCOMPLETE per leg (E3, E5).** Each leg became a `verify: incomplete` red, a -N
   continuation and a fresh session that re-reads the whole chain, and the tripwire counts the result as a growing
   chain. A leg that is gated, planted and keeps next green should hand back `COMPLETE:` with `next:` and land; the
   brief template for legged stories should say so. This would also have caught finding 3 earlier, because each
   landing re-measures against a moving next.
5. **Auto-chaining on evidence-only hand-backs while a ruling is open (seen in the predecessor).** PRODUCTS-ONE-BINARY-2
   and -3 were drafted and run automatically from DO NOT LAND (evidence only) hand-backs while #10119 was open; -3 did
   nothing but raise challenge #10152 (both agents flagged it: #10132, #10152). That is about 0.4 agent-hours, two
   admissions and two reds for no work. If the dispatcher still chains a DO NOT LAND whose only next step is an open
   ruling, it should hold until the ruling is resolved.

## Cost vs gain

* Cost: about 11 agent-hours across the theme ($25.16 for this chain), about 18 gate/plants/counts/test jobs on build
  hosts, two merges with next pending in CI. Nothing landed yet; -3 (legs 1-4) is in the CI queue.
* Gain, measured: 73 -> 26 products test binaries (the owner's stated want, #169); products-unit CPU about -50% on
  helper and library edits and -70% cold; cold build wall about -15% (~35 s) on one loaded host.
* Gain, absent or not shown: library-edit wall (no change within noise); warm gate wall (brief step 3, never
  measured); disk and SSD writes of the target directory (likely real with 47 fewer linked test binaries, never
  measured, and relevant to the SSD-wear alert of 12-09).
* Cost, measured: +0.4 to +1.0 s wall per one-file products edit, paid on every such edit; a second home for products
  tests in every tool (affected, nextest filters, plants, records) until leg 5 is done.
* The products test units are a small slice of a library-edit build (27-42 unit-s, ~22 s wall on the second host)
  against a 20.5-min story gate median; this chain does not address the open +61% gate trend and should not be
  cited as doing so.

## Recommendation

Continue with a named change:

1. Let PRODUCTS-AREA-BINARIES-3 land through CI as handed back (legs 1-4 verified).
2. Run leg 5 (the `runtime` area, 19 modules) as one final run, scope frozen: the move, the plants-judge routing only
   if it is cheap, and the brief's step 3 net table measured in CPU seconds (rusage), unit count, binary count and
   target-directory bytes, with wall only on a quiet booked host or labelled noisy. Stopping at 4 areas is worse than
   finishing: it leaves two homes for products tests in every tool for good, while leg 5 costs one run.
3. Restate the gain on the record: what #10119 bought is the binary count, about half the products-unit CPU and ~15%
   cold-build wall, at +0.4 to +1.0 s per one-file products edit, not "library ~335 -> ~20 unit-s". The owner
   accepted the trade on the larger figure, so confirm it (ruling below).
4. Open no further products-build-cost story (finer areas, one binary, opt-level experiments) on the old figures; any
   follow-up starts from leg 5's deterministic table.

Rulings for the owner:

* #10119 was accepted on projected gains about ten times the measured ones. Confirm leg 5 proceeds under the restated
  numbers (recommend yes: one run, and the half-migrated state is a standing cost).
