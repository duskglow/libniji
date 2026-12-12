# REVIEW-PRINTF-LITERAL-SPAN: independent review of chain PRINTF-LITERAL-SPAN

Trigger: rabbit-hole tripwire, 2026-12-12T23:23Z: 4 runs, 7 legs, 3 continuations, 3 reds, 9.9 agent-hours,
$20.08, "no measured gain in runs.impact". Members: PRINTF-LITERAL-SPAN, -2, -3, -4 (-4 is verifying its jobs and
waits on ruling #12030; PRINTF-PLAN-ONCE is stacked on it).

## Verdict

Not a rabbit hole in its core, but its last half was spent on a bar chase and on process. The gain is real, measured
and large; the brief's main bar (at most 1 instruction per literal byte) has been met since -2's second leg. About
two thirds of the $20 went to bringing a few-instruction cost on short formats back down (it went +27, then +5,
then +8 once counted on release builds) and to the branch aging in queues. Recommendation: **continue with a named
change**: decide #12030 now on a workload count, land O2, and stop the residual chase. No more layout legs.

## Premises that look false

1. **The tripwire's "no measured gain in runs.impact" is wrong.** The runs table row for PRINTF-LITERAL-SPAN-4
   records measured release gains: snprintf `"%d"` + 4000 literal bytes 20770 -> 2605 instructions, and
   `"request %d served, all good"` 641 -> 611. Running `tripwire.chains()` read-only on the ops database gives
   0 gains for the chain. Cause: the "superseded" rule (liella-ops `ops/tripwire.py`, OPS-HONEST-INPUTS #10281)
   marks any chain member that some story is `stacked_on` and that has not landed as superseded. It does not check
   that the stacking story belongs to the same chain. PRINTF-PLAN-ONCE (chain stem PRINTF-PLAN-ONCE) is stacked on
   PRINTF-LITERAL-SPAN-4, so -4's gains are dropped. -2's and -3's are excluded correctly: their continuations
   carry them. Fix: count a member as superseded only when the story stacked on it has the same `chain_stem`.
   Flagged as #12039.
2. **#11310's "+5" bar rested on fast-profile counts and a harness defect.** #11259 accepted "+5 on `"%d"`" on
   condition (1): the numbers had to be release counts. -4 recounted with `NIJI_FULL_PROFILE=1` and found the same
   two-site shape costs `"%d %d"` +38, and the kept single-site shape costs `"%d"` +8 (402 -> 410, 2.0%).
   -3's `"%d %d"` -8, which #11310 quotes, came from a story-local loop that passed one argument, so the second `%d`
   formatted a stale register. The bar's base also moved, from 385 (fast profile, Zen 1) to 402 (release,
   Haswell-EP). An absolute "+5" carried across profiles and hosts is not a stable bar. As a share of the base the
   gap is 1.3% against 2.0%: 3 instructions.
3. **The original bar "no existing printf row is worse" (PRINTF-LITERAL-SPAN brief) could not be met by any design
   that routes on format length.** -3's layout experiments (A, A', G, I, J) and -4's (H1, O1, O2) all show it.
   #11259 already replaced it with a trade. CLAUDE.md's "keep only changes that make no measured row slower" also
   differs from thread_common principle 4, "no real workload gets slower overall". Every leg since -2/2 has been
   squeezed between those two rules.
4. **"Log lines are mostly literal text; every printf with literal text pays this"** (premise of every member) has
   not been measured at workload level. Both workload rows that run printf (wl_workloads: printf-loop
   `"%s %d %x\n"`, gawk-printf `"%d %s %x %.3f\n"`) use short formats with little literal text. They exercise the
   cost side of this change, not the gain side. The gain is measured on micro rows only: the 4000-byte tail and
   the 16- and 26-byte formats.

## Cost vs gain

| member / leg | cost | calls | what it bought |
|---|---|---|---|
| SPAN /1 | $0.63 | 25 | nothing: admitted before the pillar-1 cursor existed; red "no jobs named" |
| -2 /1 | $3.51 | 97 | span search in every format reader: 6.1 -> 1.40/1.49 instr per literal byte (+82 at T=0) |
| -2 /2 | $4.04 | 107 | byte search vectorised (D-4.75): 0.54/0.63 per byte, **bar met**; T=0 +27 |
| -2 /3 | $1.94 | 71 | +27 still open; red by ruling #11148 |
| -3 /1 | $4.63 | 121 | +27 -> +5 (fast profile), five layout experiments, cause of the frame growth not found |
| -4 /1 | $4.70 | 121 | purity red fixed (one planner, `bytes::Bounded`); release recount: +8, harness defect found |
| -4 /2 | $0.63 | 22 | reran gate/plants/counts after origin/next moved (merge touched no printf code) |

Measured gain (release, against origin/next): `"%d"` + 4000 literal bytes 20770 -> 2605 (8x; 0.55/0.64
instructions per byte, against 5.1 on next); 26-byte format 641 -> 611 (-4.7%); 16-byte format -6. Measured cost:
`"%d"` +8, `"x=%d"` +8, 15-byte format +4, `"%d %d"` +6. Status: **measured** on micro rows. Workload effect:
**unmeasured** (premise 4).

Split: about $7.5 (38%) built the gain (-2 legs 1-2). About $6.6 (33%) chased the short-format residual (-2 leg 3,
-3). About $6.0 (30%) was process: the unblocked admission, the purity fold forced by branch age, and job reruns
after a merge that touched no printf code.

## Processes due for a rethink

1. **Tripwire gain accounting** (E4, E7): see premise 1. Any chain with a follow-up story stacked on its latest
   member reports no gain, so a reviewer is called on an untrue number. This costs one review run per affected
   chain.
2. **A ruling that settles a code review does not settle the review** (FRICTION 24). #11310 was resolved without
   `code-review decide`, the branch waited 21 h, the purity check landed meanwhile, and red #3 followed. That red
   cost most of -4 leg 1. Resolving a ruling attached to a review should decide the review in the same action.
3. **Trade bars in absolute instructions on whatever profile was at hand.** A bar that a ruling sets should name
   the profile (release) and be a share of the base, or better a workload row. Counts used as ruling evidence
   should come from the release profile by default.
4. **Story-local count harnesses** (`counts.sh` in each leg's work directory). The `"%d %d"` one-argument defect
   went unseen through a code review and a ruling. The rows this chain is judged on (`"%d"`, `"x=%d"`,
   `"%d %d"`, 15/16/26-byte formats, the 4000-byte tail) belong in `bench/` beside `snprintf_lit200`. Then every leg
   and its base measure through one checked harness with `bench --compare --counters`.
5. **Job evidence voided by unrelated merges.** -4 leg 2 reran gate, plants and counts because origin/next moved.
   The merge changed only open_memstream read-back code and tests, nothing in the change's affected set. The CI
   train is the FULL gate anyway. Accepting story jobs whose tested content differs from the head only outside the
   affected set would save legs like this one. That loosens a verification rule, so it is listed as a ruling.
6. **Admission before a pillar exists** (SPAN/1): the dispatcher admitted a story whose brief made the pillar a
   precondition, and then went red for "no jobs". That was small here ($0.63) but avoidable: a pillar named in a
   brief should be a `Stacks-on:` at submit time.

## Recommendation

Continue with a named change, not as is:

- Decide #12030 on one workload count: printf-loop and gawk-printf instructions on -4's head against its merge base
  (one counts job on the release-count host). Decision rule: if neither row exceeds its `wl_thresholds.tsv` bound,
  accept O2 under #11259's terms (bounds tightened, trade recorded) and land. If a row does exceed it, land
  nothing, record the numbers, and fold the residual into the follow-up below.
- Do not start another leg on the 3-instruction gap to #11310's bar. #11259 already named chasing 5 instructions
  with no lead as the rabbit hole.
- -4's systemic follow-up (render_simple's argument readers generic instead of `&mut dyn FnMut`) is worth a story
  only with its own measured gain on the short-format rows, not as a landing condition.
- PRINTF-PLAN-ONCE: measure the re-plan cost first. -4's handoff records the 40-byte plan-cache limit and the
  boundary `strlen` as below the brief's thresholds.
- Fix the tripwire's superseded rule (premise 1) before the next E4 review of any chain with a stacked follow-up.
