# REVIEW-LAYOUT-DYN-TRACE: independent review of chain LAYOUT-DYN-TRACE

Kind: planning (no code changes). Reviewed 2026-12-11 by an agent with no stake in the chain.
Trigger: the rabbit-hole tripwire, cost $21.17 >= $20 (4 runs, 6 legs, 3 continuations, 2 failure reds,
8.5 agent-hours, "no measured gain in runs.impact").

## Verdict

**This is not a rabbit hole.** The change is finished. Code review approved it (CR-LAYOUT-DYN-TRACE-3-R2, 0
blocking), and the last member (LAYOUT-DYN-TRACE-4) handed back COMPLETE on a merged head with a green direct gate
and 2 of 2 plants caught. Only landing is left. The gain was measured twice and stored in runs.impact. The tripwire
did not count it because of how it treats superseded chain members. **Recommendation: continue as is.** Land
LAYOUT-DYN-TRACE-4 and open no new work on this chain. If CI conflicts again, the next run is merge-only. Separately,
fix the three pipeline defects listed below. Each one made this chain look worse than it is, or cost it a run.

## The premise, checked

| Claim in the tripwire | Check | Result |
|---|---|---|
| $21.17, 4 runs, 6 legs | runs 2821 ($11.00, 3 legs, 300 calls), 2873 ($2.61), 2892 ($6.02, 140 calls), 2933 ($1.53) | correct |
| 8.5 agent-hours | 3.32 + 1.07 + 2.68 + 1.47 h | correct |
| 2 failure reds | verify (gate2 failed) and code review; the CI CONFLICT red is excluded by design | correct (3 reds in total) |
| "no measured gain in runs.impact" | runs 2873 and 2892 store measured `faults` entries that is_gain() accepts (below) | **false as stated** |

Why the gain is not visible: `ops/tripwire.py` (OPS-HONEST-INPUTS, #10281) marks a member as "superseded" when a
continuation is stacked on it and the member itself has not landed. Superseded members' gains are skipped, on the
assumption that "its continuation re-measures what carries forward". Members 1-3 are all superseded. Member 4 was
briefed as merge-only ("No other work", coordinator note), and it rightly did not re-measure (#10919). It reported
one `unblock` entry, which counts as no gain. So the chain's two measured results are dropped for good, even though
the change they measured is exactly what will land. Every chain that ends in a merge-only continuation has the same
blind spot.

The cost-threshold firing itself is correct. The tripwire fires on cost whatever the gain until a gain lands, and the
merge-only run's $1.53 took the chain from $19.64 to $21.17. The tripwire fired one second after that hand-back
(12:51:39Z / 12:51:40Z).

## Cost vs gain

**Gain: measured, not yet landed.** Head vs next, Haswell-EP, median of 11, ASLR off, loader proved (run 2892):

| Row | Faults before | Faults after |
|---|---|---|
| empty dynamic main | 50 | 48 |
| ls /usr | 114 | 109 |
| gzip --version | 72 | 69 |
| sort --version | 221 | 217 |
| diff --version | 101 | 102 (cold window shift; ruling #10796: land, follow-up owed) |
| make --version | 133 | 134 (same cause) |

Over the 23 rows, faults fell in 17, stayed equal in 4 and rose by 1 in 2 (net -27). Instructions moved by -5 to +1
per row, which is flat. Run 2873 measured the same direction on its own base (empty dynamic main 56 -> 54, ls /usr
124 -> 118). The first brief's estimate was "up to -4 of 56 (empty) and up to -16 of 124 (ls /usr)". The measured
result is about half of the estimate for the empty main and about a third for ls. It is real but modest: about 4% of
dynamic start-up faults, and page faults are libniji's largest start-up gap (PERF-GAPS-1210).

**Price paid at build time:** the dynamic trace and relink add 12-50 s to an uncached `cargo xtask so`, depending on
host and load. Measurements: +12.5 s on a loaded host in run 2821, trace-at-build-ldso 37.5 s + libc-dyn-layout 12.1
s in run 2873, and a 16.2 s relink step in run 2892. That is still far under the pre-INT3 trace-at-build (419.5 s),
so the brief's build bar is met. It does fall inside the window of the open story-gate trend alert (+40%, 20.5 ->
28.6 min). It is too small to explain that trend, but it should be named there rather than left unmeasured.

**Where the $21.17 went:**

| Run | Cost | What it bought | Avoidable? |
|---|---|---|---|
| 1 (3 legs) | $11.00 | the change, the tracer under libniji's loader (RUNPATH fix), the 18-program table | Partly. It handed back with gate, plants and counts still queued (9 jobs ahead on the build host, #10569). The gate then failed on a stale tracer test and clippy, which the run would have fixed itself had the gate ended in time. |
| 2 | $2.61 | fixed those reds; the first measured counts | Cost of red 1 |
| 3 | $6.02 | review blocking 1: the relink duplicated libc.so.6's link input and checks and would have dropped next's new .data1 step. Fixed by one shared prepare/check function. next merged twice (budget extended). | The review finding was real: a correct-by-construction fix to a real defect. The second merge was caused by next moving under a stacked branch. |
| 4 | $1.53 | merge conflict in tools/hottext/trace_gdb.py with a story landing in parallel | Pipeline cost, not this chain's work |

The upstream theme cost is outside the tripwire: LAYOUT-STARTUP-EXPORTS-HOT and -2 ($4.05; -2 was closed as a
duplicate of this chain, #10403) and HOT-TRACER-INT3 and -2 ($7.02, landed, with their own gain: trace-at-build
419.5 s -> about 87 s). The theme total is about $32, and about $11 of it bought a separate landed gain.

## Premises that look false

1. **Tripwire: "no measured gain in runs.impact"** (`ops/tripwire.py`, `message()`; the superseded rule above).
   Contradicted by runs 2873 and 2892, which hold 8 measured fault entries in the good direction. The rule assumes
   a continuation always re-measures, but merge-only continuations (coordinator notes, `tools/merge_only.py`: "No new
   work") are told not to.
2. **LAYOUT-DYN-TRACE-4's "## Why it keeps going red"** says the conflict is "the one-line static_list array in
   xtask/src/main.rs, and the files XTASK-SPLIT moves". The actual conflict was `tools/hottext/trace_gdb.py`
   (CI event 11:19:24Z). The same paragraph appears word for word in EBC-MODE-TYPES-5 and XTASK-SPLIT-4. It was
   pasted across chains rather than written for this one. It did no harm here, because the agent resolved the real
   conflict, but a "why" section that names the wrong cause defeats the owner's 11-10 rule.
   `tools/merge_only.py` would have generated a correct red history. This brief was hand-made instead (Effort high,
   140-call budget rather than the merge-only budget).
3. **The carried premise in every continuation brief.** Member 4's Premise line still describes next af9a58a2f
   ("hot group 0x20000-0xafa4e"), and every number carries "(to recheck on current next)" three times. The cause is
   that `tools/draft_continuation.py` `tag()` re-marks numbers that are already marked, so the marker grows by one
   copy per generation. `tests/test_draft.py` tests only one generation.

## Processes due for a rethink

1. **Gains across merge-only continuations (tripwire, E4/E5).** Either (a) the merge-only continuation copies its
   approved parent's impact entries forward, marked carried, or (b) the tripwire does not treat a member as
   superseded when the continuation's cause was a NOT_FAILURE_RED (CI CONFLICT) and the change is unchanged. Option
   (b) is a small change in `chains()` (estimated, not written) and needs no agent cooperation. I recommend (b).
2. **Hand-back before the named jobs end (E1, E3).** Red 1 came from handing back while the jobs were still queued
   behind 9 jobs, two of them 8-core plants. Run 1 then cost a red, a verify hour and a $2.61 continuation. Run 1 was
   also already 300 calls over 3 legs against a 140-call budget. When the queue on the role's host makes named jobs
   unable to end before the deadline, a `PENDING JOBS` park (or admission to a host with free slots) is cheaper than a
   red plus a continuation.
3. **The libc.so.6 link pipeline in xtask/src/so.rs is a hotspot (systemic).** Three stories (LIBC-DATA-STARTUP-PAGES-2,
   GETOPT-STATE-SO-PAGE and this chain) added steps to the same link in two days, and this chain paid twice: review
   blocking 1 and the second merge in run 3. Run 3 built the shared prepare/check function the review asked for, and
   that is the right correct-by-construction fix. Once it lands, any new link step goes into that one function and
   is covered by its check sequence. The coordinator should tell stories touching so.rs this, rather than have each
   one rediscover it.
4. **Single-fault layout follow-ups.** Owes #478 (diff/make --version +1 each, from this chain), #481 (printf-loop +4
   after TEXT-CURSOR-3) and #489 (six bench rows) are all one-window layout shifts, each waiting on a separate
   measurement or story. One layout measurement after LAYOUT-DYN-TRACE lands can settle all three. Each should not
   become its own chain.

## Gate rows at zero headroom (not this chain's, seen in every leg)

`init_fork_child` page faults 715 of 715, `init_short_programs` 345 of 345, and dynamic empty openat 5 of 5 (#10701,
#10918), present in the earlier legs' gates too and not from this change (#10701). The next layout-moving story that shifts one page here goes red on
a bound and not on its own change. This belongs to the bounds owner, not this chain.

## Recommendation

- **LAYOUT-DYN-TRACE:** continue as is. Verify and land member 4 (b6eaac3ce). Then close members 1-3, as the holds
  already say. Pay owe #478 (the --version-shaped probe) as a small story with a fixed scope, ideally folded into the
  one post-landing layout measurement above. Do not continue this chain beyond landing.
- **Tripwire:** fix the superseded-gain blind spot (process 1). Until then, read "no measured gain" on a chain whose
  last member is merge-only as "look at the earlier members' runs.impact".
- **Continuation briefs:** make the recheck marker idempotent, and generate the "why it keeps going red" section from
  the chain's own reds instead of pasting it.
