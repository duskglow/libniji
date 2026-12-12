# Independent review: chain STATIC-DATA-BIN-ROOM

Reviewer: REVIEW-STATIC-DATA-BIN-ROOM, 2026-12-11 (about 16:30 UTC). This review is read-only: no code, settings or
stories were changed.

Trigger: the rabbit-hole tripwire ($21.54 >= $20). Chain: 4 runs (STATIC-DATA-BIN-ROOM, -2, -3, -4), 7 legs,
3 continuations, 3 reds, 11.6 agent-hours, "no measured gain recorded in runs.impact".

## Verdict

**Not a rabbit hole in its gain. It is a scope problem in how the work was continued.** Since member 1 the chain has
measured a real gain: the static `.data1+.bss` start-up bin went from 12,232 to 11,768 bytes of 12,288 (headroom 56
-> 520 bytes, 9x). Threaded and single-threaded fork faults are measured unchanged. It also added a reason-column check
and the fork::USED design (D-X.235). None of it has landed: each continuation added work, the branch fell behind next,
and each leg re-gates on a moving base. The two problems that started the chain have both been solved another way on
next. So what is left buys margin, not an unblock.

**Recommendation: continue with a named change: freeze the scope and land.** The running member -4 (or a single S
continuation) merges origin/next, re-gates, and hands back what it has. If the spawn missing-mark plant can be fixed
cheaply in that leg, fix it; otherwise drop that one test and its plant from this branch. The remaining #498 tests
(thread caches, stacks, and spawn if dropped) go into a new story from next once this lands. No new scope goes into
this chain.

## Premises that look false

1. **"no measured gain recorded in runs.impact" (tripwire, the review brief and the context page).** runs.impact
   does hold measured gains for this chain:
   run 2858 (member 1) `size 12232 -> 12168, measured`; run 2914 (member 3) `size 12168 -> 11728` and `.data1
   12208 -> 11760`, both measured. Member 4's branch report adds `size 12232 -> 11768` and threaded-fork faults `7 -> 7`
   (child) and `4 -> 4` (parent), all measured. The tripwire drops these on purpose (ops/tripwire.py, OPS-HONEST-INPUTS
   #10281): a member that was continued counts as "superseded" and reports no gain, and the live member has no impact
   until it hands back. So any chain that is continued after every red shows zero gain for as long as it runs. The
   tripwire cannot tell "work with no gain" (a rabbit hole) from "a measured gain that has not landed" (landing
   friction), which is what this chain is.
2. **"3 failure reds".** Only one of the three is about the work:
   - member 1: verify red from s17 set-id and user-namespace tests on a build host that refused `unshare -r` host-wide
     (#10672, #10685; another story hit the same host fault). This was a host fault, as the coordinator noted at 05:45Z.
   - member 2: handback-check red on a train-owned file. The branch had already restored the file (a566f1a33), and
     its tip 05065448a passed handback-check at 08:59Z. But the report's `head` named the earlier code head e002402f8,
     and the dispatcher judged that commit. This is a hand-back mechanics red, not a code red.
   - member 3: code review blocking 1 (threaded-fork faults never measured). A real finding. Member 4 measured it:
     no regression (7/4 before and after, both profiles), and it now has bounds.
3. **The chain's original premise no longer holds on next.** The brief rested on two 8-byte failures: getopt's state
   (LIBC-DATA-STARTUP-PAGES) and EBC-DERIVE-ONCE's record. STATIC-MALLOC-REALLOC-KEY-4 landed getopt's state in the
   shared library's start-up cluster only (merged into member 3, #10861). EBC-DERIVE-ONCE took the coordinator's route
   (a derived-once record is not start-up state) and is queued for CI after its 5th member. Nothing waits on this
   chain now. The remaining value is headroom and the structural checks, which are worth landing but not urgent.

## Processes due for a rethink

1. **Continuation briefs gather scope (E3, E4).** Member 1 was briefed S: move non-start-up members out, report the
   bytes, and add a reason check. Most of the bytes (about 444) came from the fork tier, and four rulings and notes
   widened that into new work:
   - #10690 placed the fork tier by layout;
   - #10721 replaced it with fork::USED "in-story", size M;
   - the review asked for a threaded-fork measurement (fair);
   - the -4 brief added "Also close the coordinator's point #498": five behavioural fork tests with plants.

   #498 is coverage for D-X.235 and stands on its own. It now drives legs 2 and 3 of member 4. Leg 3 started about
   38 minutes before the run's deadline, according to member 4's report, so it may well need a member 5.
   The 12-09 practice (#9806: a mechanics red gets a scope-frozen S "fix and land" continuation; follow-on work is a
   new story from next) was applied to -3 ("no other work"), then dropped for -4. Recommend making it the rule for
   every continuation, not just mechanics reds: added scope is a new story stacked on the landed result.
   REVIEW-XTASK-SPLIT (plan/reviews/REVIEW-XTASK-SPLIT.md) found the same failure today in another chain: the work
   was sound, but landing did not converge without a freeze. With two chains, this is a pattern. It should be fixed
   where continuations are briefed, not chain by chain.
2. **Stacked continuations drift from next.** -4's branch is 190 commits behind origin/next and conflicts with it
   (#11088). -3 had to merge next once already (#10861). Each merge means another full gate, plants and counts run.
   Landing early is cheaper than landing complete.
3. **Report `head` vs branch tip.** Member 2's red came from handback-check judging the report's `head`, which an
   agent can read as "the code head", while the tip that lands already had the fix. Member 4's report has the same
   shape (head 3baa69131, tip dcb44315f). Either the report shape says plainly that `head` is the final pushed tip,
   or the train-owned check judges the branch tip. The second is correct by construction.
4. **Tripwire gain accounting (E4 indicator).** See premise 1. The cheap fix: report "measured gain, not landed"
   (the latest superseded member's measured, good-direction entries) separately from "no gain". The owner's frame
   check could then separate landing friction from a rabbit hole without a review. The rule that a superseded run
   does not count as a landed gain stays.
5. **Host-fault reds count as failure reds.** Member 1's red was a host fault, flagged by the agent mid-run (#10672)
   and confirmed by the coordinator. It still counts towards the tripwire's red total. A verify red whose failing
   tests are all named in an accepted host-fault flag should count as not-failure, like the existing
   `NOT_FAILURE_REDS` prefixes.
6. **Refresh with little wall time left.** Leg 3 of -4 started about 38 minutes before its deadline. Its work (a
   probe of the reference, re-plant and re-gate) cannot finish in that time. A refresh that cannot end before the
   deadline is spent on a hand-back the next member then repeats.

## Cost vs gain

| member | run | agent-h | cost | result | red cause |
|---|---|---|---|---|---|
| STATIC-DATA-BIN-ROOM | 2858 | 1.7 | $4.28 | bin 12,232 -> 12,168 (measured), reason check | host fault (user namespaces) |
| -2 | 2884 | 3.2 | $6.88 | fork::USED design, size M ruled in-story | mechanics (report head) |
| -3 | 2914 | 3.3 | $2.90 | bin -> 11,728 (measured), merged next | review: threaded fork unmeasured |
| -4 (running) | 2953 | 3.4 so far | ~$7.5 so far | threaded fork 7/4 = base (measured), bounds; 3 of 5 #498 tests | (not ended) |

Gain: **measured, not landed**. Start-up bin headroom 56 -> 520 bytes, no fork fault change. Also a check that each
bin member states why it is there, and fork children reset only the subsystems the parent used. The gain does not
yet show in E3 (no landing). The bin pages touched at start are unchanged (3 before and after), so no user-visible
speed or fault gain is claimed: the gain is robustness against the next 8-byte addition.

## A recommendation

Continue with a named change: **freeze scope and land.** One more leg or one S continuation: merge origin/next,
re-gate, plants on the final head, hand back COMPLETE. Drop the spawn test if its fix is not cheap. Remaining #498
tests become a new story from next. The pre-existing system()/SIGINT difference (#11087) stays a separate ruling;
it is not this chain's change. If the land leg goes red again for anything other than a real defect in the
branch's own code, stop the chain and re-brief from next.

Update, 16:34 UTC: the coordinator accepted the premise challenge (#11096) and submitted STATIC-DATA-BIN-ROOM-5.
It carries the merge with next, the surviving plant fixed, the last two #498 tests (thread caches and stacks), and
the #11087 ruling: drop the SIGINT/SIGQUIT restore in a fork child of a parent inside system(). That is a behaviour
change in system(). This review recommends otherwise. -5 should merge, re-gate and land. The two remaining tests
and the #11087 behaviour change should be their own story from next. Each re-merge of a 190-commit gap costs a full
gate, so the more -5 carries, the likelier a -6 becomes. The stop rule above applies to -5.

Also seen (not this chain): many gates since 12-10 warn at 0% headroom on `init_fork_child` (715 of 715) and
`init_short_programs` (345 of 345) page-fault bounds (#10615, #10670, #10701, #10767, #10840, #10843, #10918, #11017).
That is the same "limit at zero headroom" pattern that started this chain.
