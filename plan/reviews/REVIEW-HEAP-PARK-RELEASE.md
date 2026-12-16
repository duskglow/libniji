# REVIEW-HEAP-PARK-RELEASE: is chain HEAP-PARK-RELEASE a rabbit hole?

Independent review, 2026-12-16, on the rabbit-hole tripwire (8 legs >= 8). Reviewer has no stake in the chain.

**Verdict: not a rabbit hole. Continue with a named change.** The heap code converged in leg 5 (code head 6cc2363dc).
Legs 6 to 8 changed no heap code. They went to an exact start-up fault bound in the fast build profile, which does
not ship, then to a merge conflict and an edit of a generated file. The measured gains exist but sit in the members'
reports. They are not in `runs.impact`, because nothing has landed yet. The large memory gain was measured on leg 1's
design, before legs 3 to 5 changed it, and nobody has re-measured it on the head that will land. The process
findings below cost more than this chain did.

## What the chain is

Item P2 of `docs/plans/MEM-FOOTPRINT.md` (libniji#42, desktop memory): when a thread exits, its parked heap cache
stops holding slabs and kept large blocks. 4 members, 8 legs, 12:55Z to 18:40Z on 12-16, 5.0 agent-hours, $12.95.

| Legs | Member | Work | End |
|---|---|---|---|
| 1-2 | HEAP-PARK-RELEASE | Retire each class's current slab at park; tests, plants, counts | COMPLETE, code review approved; then CI red: `heap_threads::a_new_thread_takes_over_a_parked_cache` (tests-interposed step) |
| 3-5 | -2 | Test fixed; the most recently parked cache keeps its empty slabs warm within the kept budget (thread churn 29.0k -> 13.9k user instructions per pair); park code cold; `thread_churn` row committed | INCOMPLETE: LAYOUT-JITTER (dynamic `true` fast 48 > 47); verify red |
| 6 | -3 | Layout analysis: `.startup_ro` does not move; +3,520 B text, of which 2.2 kB is the change's own cold code and the rest is inlining churn elsewhere; `getenv` newly outlined | INCOMPLETE; red "no jobs named" |
| 7-8 | -4 | Owner ruling: land with the bound set to the measurement; `DYN_TRUE_BOUND =48/45` (D-X.1004); gate and plants green on c01068687 | handback-check red: conflict in `hot_text_bounds.tsv`, and an edit of the train-generated decisions view; leg 8 running |

## Premise check (the tripwire's numbers)

1. **"No measured gain recorded in runs.impact."** That is true of the table but misleading: `runs.impact` fills at
   landing, and nothing has landed. Each member's report records measured impact:
   - -1: private dirty after 8 threads exit, 16,508 -> 1,116 kB;
   - -2: thread churn, 29,046 -> 13,895 user instructions per pair;
   - -3: burst Private_Dirty after exit, 950 -> 680 kB.

   So the gain is measured but not landed, with the caveats under Cost vs gain.
2. **"3 reds that were not INCOMPLETE hand-backs by design."** Only one of the three reds is a work defect: -1's CI
   red, a test of the changed behaviour that the story's gate did not run.
   - -2's red is the verify of the `INCOMPLETE: LAYOUT-JITTER` hand-back that the coordinator's refresh asked for.
     Its named final gate failed on exactly the jitter row, as expected.
   - -3's red is "no jobs named in the hand-back", after a coordinator note that said "hand back now". Its plants
     run had tested an older head.
3. **"8 legs."** Correct (2 + 3 + 1 + 2). Legs 1 to 5 produced the code. Legs 6 to 8, three of the eight, produced
   no code.

## Cost vs gain

Cost: 5.0 agent-hours, $12.95, 4 runs, 3 continuations, 3 reds (1 a work defect). That is in line with the costliest
theme of the same day (LIBM-LD-DD-CORE: 5.7 agent-hours, measured gain).

| Measure | Program, head | Base | Head | glibc | Evidence |
|---|---|---|---|---|---|
| Private dirty after 8 threads exit | `gui.c` (scratch, not committed), leg-1 head 2ac138644 | 16,508 kB | 1,116 kB | ~1,250 kB | measured, superseded design |
| Same | final code head 6cc2363dc | - | **not measured** | - | absent |
| 8-thread burst Private_Dirty after exit | committed burst shape, 6cc2363dc | ~950 kB | 592-768 kB | 292 kB | measured in leg 5; -4's report marks it `measured: false` |
| Thread create+exit, user instructions per pair | `cbench_malloc thread_churn`, 6cc2363dc | 5,277 | 13,895 | 15,597 | measured |
| Same, all instructions per pair | same | 83,972 | 92,528 | 80,348 | measured; accepted cost (#13155), fix-forward in P3 |
| Dynamic `true` start-up page faults, release (ships) | c01068687 | 45 | 45 | - | measured |
| Same, fast profile (gate builds only) | c01068687 | 47 | 48 | - | measured |
| `cbench_malloc malloc_free_*` | leg-1 head | 121.2 | 121.2 | - | measured |

Reading:
- The large win, about 15 MB per 8 exited threads on the plan's GUI shape, was measured only on leg 1's design.
- Legs 3 to 5 then changed the design: the most recently parked cache of each shard keeps its empty slabs warm, up to
  the kept budget (1 MiB at the default of 4 slabs), to win back the thread churn cost.
- From the mechanism, most of the GUI-shape win should survive. That is an **estimate**, not a measurement.
- The shape that *was* measured on the final head shows a smaller gain (20-38%) and stays 2.0-2.6x glibc.

## Premises that look false

- **F1. The chain's memory premise was never re-measured on the head that lands.** The briefs say "26-28 MiB after 8
  threads exit, about 3.3 MiB per thread; glibc keeps 1.3 MiB". The -4 brief carries this premise with "(to recheck
  on current next)" four times, but its "Do only this" scope excluded a recheck.
  - Leg 1 measured the base at 16,508 kB, not 26-28 MiB. P1 (`MADV_NOHUGEPAGE` first) landed in between, and the
    plan's 26,200 kB predates it.
  - The release note on the branch says a process "no longer holds memory for threads that are gone". Its measured
    basis is leg 1's design (see the table).
- **F2. "Still below glibc" (ruling #13121, the leg-1 approval) holds for user instructions only.** The approval
  rested on the scratch program's user instructions (15,899 -> 53,559 against 58,020).
  - On the committed row, the head is below glibc in user instructions (13,895 vs 15,597). In all instructions it is
    above glibc (92,528 vs 80,348, +15%) and above the base (+10%; user instructions 2.6x).
  - #13155 accepted this with a fix-forward in P3.
  - The committed budget row (`thread_churn`, `ratio_host 1.00`) counts user instructions and minor faults only, so
    the ratchet does not see the kernel-side excess.
- **F3. The "jitter fault loss" in the owner's ruling of 12-16 does not reach users.** The ruling reads: "This fix
  seems like a bigger win than this jitter fault is a loss". On the head, the release row (what ships and what every
  benchmark uses, `docs/architecture.md`) is unchanged at 45. The +1 fault exists only in the fast profile.
  - The decision to land stands, and is stronger than the ruling assumed.
  - Owe #780 and the comment above `DYN_TRUE_BOUND` both record "P2 landed with +1 start-up fault". That overstates
    the shipped effect and should be made exact ("fast profile only; release unchanged"), so that LAYOUT-JITTER-PLAN
    sets its priority from the real cost.
  - This review could not read the question put to the owner (#13160); it is outside the sources the review may read.
    So I cannot say which memory numbers the owner weighed.
- **F4. The tripwire's premise** is covered under Premise check, items 1 and 2.

## Processes due for a rethink

- **R1. The exact fast-profile start-up fault bound blocks stories on layout jitter, again and again.**
  - Seen in HEAP-ADDRESS-SPACE-9 (11-20) and TRUST-REPORT-6/7 (12-13: two legs and a held -8). Seen again in this
    chain (legs 5 to 7, two reds, an owner ruling) and in the parked locale-catalog change.
  - Each time, the owner or the coordinator rules on one fault of jitter.
  - The systemic fix, LAYOUT-JITTER-PLAN, is running.
  - Until it lands: when a story adds one fault in the fast profile only, the release row is unchanged and the story's
    own code is cold, record the fault and route it to LAYOUT-JITTER-PLAN without holding the story.
  - That amends owner ruling #4347 ("no waiver"), so it is a ruling for the owner.
- **R2. The tripwire's gain and red sources.**
  - `runs.impact` fills only at landing. A chain whose code is done but waits on a gate artefact therefore reads
    "no measured gain". The tripwire could read the latest member's report (`measured: true` entries) and print
    "measured, not landed".
  - It could also leave out reds that are the verify of an INCOMPLETE hand-back the coordinator asked for.
- **R3. Gains were measured on different programs from leg to leg, without saying so.**
  - Leg 1 used an uncommitted `gui.c`; code review note #13120 already pointed this out. Legs 3 to 5 used a committed
    burst shape.
  - The headline numbers changed by an order of magnitude between legs, and rulings used whichever number was latest.
  - The plan (§4.1, row R3) already asks for `gui.c` and `burst.c` as committed rows. P3 should start by committing
    the `gui.c` shape as a count row (release profile; base, head and glibc), the same way owe #771 does for churn.
- **R4. "Hand back now, INCOMPLETE" conflicts with the JOBS rule.** -3 was told to hand back at once, and went red for
  naming no jobs (its plants run had tested an older head). A note asking for an immediate INCOMPLETE should say what
  the JOBS line holds, for example "JOBS: none, evidence only". The alternative: the verifier accepts that shape when
  every job is listed under SUPERSEDED.
- **R5. Shared files cost a leg.** One shared file of exact bounds (`crates/core/tests/data/hot_text_bounds.tsv`) and
  a train-generated decisions view together cost leg 8. That is small, and this review did not count how often it
  happens elsewhere; act on frequency data, not on this one case.
- **R6. Leg 1's CI red.** The test that failed covers exactly the changed function, and it ran only in CI's
  tests-interposed step. The -4 brief records this as the story's own gap. `cargo xtask affected` turns on the
  interposed pass when `niji-rt` changes (`xtask/src/affected/run.rs`), so whether the direct gate should have
  selected this test is not verified here. One `affected --list` check belongs in the next AFFECTED story.

## Recommendation

**Continue with a named change.** Let -4's running leg 8 finish its merge and generated-file fix and land the chain.
No further legs on P2 itself.

1. **Measure the final head.** One release-profile count run on the final code head, against the merge base and
   glibc:
   - the GUI shape (`gui.c`: 8 threads, private dirty after exit);
   - the burst shape.

   Record the result as the chain's `runs.impact`, and put the measured number in the release note (E7). If -4's
   budget cannot hold this, it becomes the first item of P3 (owe #778), before any P3 code.
2. **Make the shipped effect exact.** In owe #780, and in D-X.1004 when it is next touched, record the start-up
   effect as "fast profile +1, release unchanged".
3. **Stop rule.** If leg 8 goes red on anything other than the merge and generated-file fix, the work goes to P3
   instead of a fifth member.
