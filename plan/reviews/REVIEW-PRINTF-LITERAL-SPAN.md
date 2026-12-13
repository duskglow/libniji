# REVIEW-PRINTF-LITERAL-SPAN: independent review of chain PRINTF-LITERAL-SPAN

Trigger: rabbit-hole tripwire, 2026-12-12T23:23Z: 4 runs, 7 legs, 3 continuations, 3 reds, 9.9 agent-hours,
$20.08, "no measured gain in runs.impact". Members: PRINTF-LITERAL-SPAN, -2, -3, -4 (-4 is verifying its jobs and
waits on ruling #12030; PRINTF-PLAN-ONCE is stacked on it).

## Verdict

Not a rabbit hole in its core, but its last half was spent on a bar chase and on process. The gain is real, measured
and large; the brief's main bar (at most 1 instruction per literal byte) has been met since -2's second leg. About
two thirds of the $20 went to bringing a few-instruction cost on short formats back down (it went +27, then +5,
then +8 once counted on release builds) and to the branch aging in queues. Recommendation: **continue with a named
change**: land O2 (ruling #12030 has since accepted it) and stop the residual chase. No more layout legs.
Rescope PRINTF-PLAN-ONCE, which now carries the residual, as measure-first (see "After ruling #12030").

## Premises that look false

1. **The tripwire's "no measured gain in runs.impact" is wrong.** The runs table row for PRINTF-LITERAL-SPAN-4
   records measured release gains: snprintf `"%d"` + 4000 literal bytes 20770 -> 2605 instructions, and
   `"request %d served, all good"` 641 -> 611. Running `tripwire.chains()` read-only on the ops database gives
   0 gains for the chain. Cause: the "superseded" rule (liella-ops `ops/tripwire.py`, OPS-HONEST-INPUTS #10281)
   marks any chain member that some story is `stacked_on` and that has not landed as superseded. It does not check
   that the stacking story belongs to the same chain. PRINTF-PLAN-ONCE (chain stem PRINTF-PLAN-ONCE) is stacked on
   PRINTF-LITERAL-SPAN-4, so -4's gains are dropped. -2's and -3's are excluded correctly: their continuations
   carry them. Fix: count a member as superseded only when the story stacked on it has the same `chain_stem`.
   Flagged as #12039 (accepted by the coordinator, 23:27Z).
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

## After ruling #12030: the PRINTF-PLAN-ONCE plan

Coordinator note 23:27Z: #12030 accepted -4's shape, with one jobs-only leg left (owe #599). PRINTF-PLAN-ONCE now
carries the bar: take `"%d"` (+8), `"x=%d"` (+8), the 15-byte format (+4) and `"%d %d"` (+6) to 0 or below against
origin/next on release. It does so with a plan cache keyed by format address and length, plus render_simple's
generic argument readers. I agree with #12030 and with ending the SPAN chain. The PLAN-ONCE plan, as written, is
not the right next step. From -4's code and measurements:

1. **Neither mechanism targets the measured residual.** The short rows are `snprintf(dst, 8, ...)`, which goes
   through `format_planned`. That path has no plan cache: the existing one (D-12.21, `PlanCache` in
   crates/core/src/printf.rs) belongs to a stream and is keyed by content. Planning `"%d"` is a 2-byte scan.
   -4 measured the +8 as code shape: the `plan_long` call in `format_planned`'s frame, frame 0x138 -> 0x148, and
   what LLVM inlines. A cache lookup on this path (thread-local slot, length check, content or key compare) adds
   code to the same frame and costs about as much as planning 2 to 15 bytes. It cannot plausibly make the short
   rows cheaper than no planning. `"%d"` and `"x=%d"` are lone conversions, rendered by `render_lone`, not
   `render_simple`, so the generic-reader change does not touch them either. That change removes H1's `"%d %d"`
   +38 (two call sites lose inlining). H1 is still `"%d"` +5 and the 15-byte format +10. **No measured shape
   reaches 0 on every row**, and #11310 noted the length check is present in every layout.
2. **An address-keyed cache would be a second cache beside the existing pillar.** D-12.21's cache is keyed by
   content. A new address-and-length cache for snprintf bypasses it ("extend the pillar, never bypass it"), and
   the purity check that caused red #3 flags exactly such second paths. It also brings the hazards the brief
   lists (threads, signals, fork, reused format memory) for a gain no one has measured. The structural option is
   to extend D-12.21's content-keyed cache to the snprintf path. That pays only where planning is a measured share
   of the call (formats with several conversions), not on 2-byte formats.
3. **The missing structural piece is the search primitive's cost on short input.** The +4..+8 is the price of
   routing on length (`bytes::Bounded` against `plan_long`). That route exists because `bytes::find_u8`'s vector
   form costs more than the plain loop on a few bytes. If `find_u8` cost about the same as the plain loop for
   n <= `bytes::SHORT`, the route could go: one call site, the frame shape of the base. Every other short search
   on the pillar would gain as well. That is a measure-first question: count `find_u8` against the plain loop at
   1-16 bytes.
4. **The bar repeats the one that started this chase.** "Every short row at or below next" is the original "no
   printf row worse", which -2, -3 and -4 could not meet. Combined with "a worse result is DO NOT LAND", it bounds
   the cost to one run (good). But it points the run at a target no known design reaches, with a cache whose
   safety surface is large.
5. **The brief is stale.** Its header says `Stacks-on: PRINTF-LITERAL-SPAN-3` (the database has -4), and its
   premise still cites -3's fast-profile numbers (390 against 385, -39..-77). The coordinator note replaces those,
   but a run reads the premise first.

Cost: 130 calls / 220k, about one -3 run ($4.6). That is proportionate only for a measure-first story with a
decision rule, not for a build-to-bar story.

## Recommendation

Continue with a named change, not as is:

- SPAN chain: as #12030 and owe #599 say, one jobs-only leg, then land. No further SPAN legs.
- Rescope PRINTF-PLAN-ONCE as measure-first, with its decision rule stated before any code. On -4's head (release),
  split the per-call cost of `"%d"`, the 15-byte format, `"%d %d"` and the 26-byte format into plan, route and
  render. Also count `find_u8` against the plain loop at 1-16 bytes. Then:
  (a) the short-input cost of `find_u8` is close to the plain loop's: drop the length route (pillar change in
  `bytes`); this is the change that can take the short rows to 0;
  (b) planning is a large share of the multi-conversion rows: extend D-12.21's content-keyed cache to snprintf
  (no address-keyed cache);
  (c) neither: stop, and record the +4..+8 as the accepted price of #12030.
- render_simple's generic readers: a separate small story judged on `"%d %d"` and the multi-conversion rows. It
  cannot move `"%d"` or `"x=%d"`.
- Judge the short-row cost on the workload rows that run short formats (printf-loop, gawk-printf; instructions,
  within `wl_thresholds.tsv`) rather than on "every micro row <= 0". Neither workload row carries literal-heavy
  formats, so the gain side has no workload row: add one only if a later printf story needs it.
- Fix the tripwire's superseded rule (premise 1) before the next E4 review of any chain with a stacked follow-up.
