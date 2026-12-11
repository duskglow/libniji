# REVIEW-TEXT-CURSOR: independent review of the chain TEXT-CURSOR

Reviewed 2026-12-11 by a planning run with no stake in the work. Members: TEXT-CURSOR (2 legs), TEXT-CURSOR-2
(1 leg), TEXT-CURSOR-3 (running since 05:55Z, nothing pushed yet). Trigger: the rabbit-hole tripwire, $30.46 >= $20,
6.8 agent-hours, "no measured gain in runs.impact".

**Verdict: not a rabbit hole yet, but it will become one without a stop rule.** The gain is large, measured and
converging. What blocks landing is an acceptance bar the chain may not be able to meet. That bar is stricter than
the owner's own regression rule and stricter than the theme's design table, and nothing says when to stop trying.
Recommendation: **continue with a named change** (section 5).

**Outcome during the review:** the coordinator accepted the stop rule (5.1) under the owner's 12-09 rule
(flag #10753, 06:58Z) and told TEXT-CURSOR-3. Items 5.2-5.5 remain recommendations.

## 1. The premise, checked

| Tripwire says | What the data says |
|---|---|
| "no measured gain in runs.impact" | Measured gains exist in both hand-back reports (`measured: true`). The tripwire skips them on purpose: a member whose branch never landed reports no gain (OPS-HONEST-INPUTS, #10281). The gain is **measured but not landed**, not absent. |
| 2 continuations | Run 1 -> 2: a real bar failure (T = 0 fixed cost 59 -> 272 on wcscmp). Run 2 -> 3: partly host-driven. The coordinator returned run 2's build host to Aqours mid-run (notes 05:44Z) and told the agent to hand back INCOMPLETE at the next clean boundary. Its only failed job was the host's user-namespace refusal (#10685, #10709). |
| $30.46 | Runs 1 and 2 only. The live run's cost is not counted yet, although its hour is: 05:53Z read 2 runs / $30.46 / 5.8 h, 06:53Z read 3 runs / $30.46 / 6.8 h. |
| 0 reds | Correct: both reds are INCOMPLETE hand-backs by design. |

Measured on the chain's head (TEXT-CURSOR-2, `8ead60961`, user instructions per call, next -> head):

| row | glibc | next T=0 / T=4000 | head T=0 / T=4000 |
|---|---|---|---|
| wcscmp_diff0 | 34 | 59 / 40059 | 93 / 93 |
| wcschr | 30 | 68 / 24068 | 104 / 104 |
| wcsspn | 57 | 126 / 20126 | 176 / 176 |
| wcstol | 214-235 | 268 / 20278 | 291 / 290 |
| strtok_r | 124 | 163 / 475 | 232 / 232 |
| strsep | 72 | 132 / 444 | 189 / 189 |
| bench wcslen_4000 | | 20035 | 2356 |
| bench strtod_c (+ _en_us, _utf8) | | 282 | 358 (+27%) |
| bench wcsstr_hit_64 / miss_64 | | 306 / 305 | 369 / 353 |
| startup_kinstr_c | | 157440 | 160851 (+2.2%) |

The owner's complaint ("1000 times glibc ... absurdly slow") is about the tail, and on this branch it is fixed:
wcscmp at 4000 units goes from 1178x glibc to 2.7x, and every wide row is flat in the tail. The price is a T = 0 fixed
cost of +23 to +76 instructions on 9 rows, of which 3 are bench rows, plus a start-up row of uncertain size (4c).

## 2. Premises that look false or unsupported

a. **The tripwire's "no measured gain".** The code (ops/tripwire.py, superseded members skipped) is honest about
   *landed* gain, but the message reads as "nothing was measured". For a reviewer or the owner deciding "continue
   or stop", the two cases are opposite: "no evidence" versus "evidence, not shipped". See 3a.

b. **The bar "every T = 0 row no worse than next before landing, never a per-function path"** (coordinator notes
   03:21Z and 05:55Z) is inconsistent with two standing decisions:
   - Owner, LOG 2026-12-09T05:53Z: "a regression may land when another story is known to fix it (confirmed with that
     agent; owe on its landing)."
   - The theme's own design analysis (docs/plans/EFFICIENT-BY-CONSTRUCTION-DESIGN-ANALYSIS.md, section 10, step 1)
     accepts "plain decimal strtol +67 until the adopter closes it" for the same pillar.

   The stacked stories that would own the residuals already exist and wait on this chain: PERF-NUM-PARSE-CURSOR
   (narrow integer and float), PERF-SPAN-CURSOR (span, strtok_r, strsep), owe #472 PERF-WIDE-CURSOR (the remaining
   wide adopters). The 05:55Z note offers a release valve ("bring that row ... as a RULING"), but it opens only when a
   row "cannot reach next's count without a per-function path". The agent can never show that cheaply, so the valve
   in practice means "keep trying".

c. **"Short strings are the common case"** (03:21Z note) is the reason given for the bar. Nobody has measured it
   (GOALS.md decision principles 1 and 6). It is plausible for narrow parsing. For wcscmp, wcschr and wcsspn no real
   workload is named. Principle 4 says "no real workload gets slower **overall**". The cheapest data for that is the
   real-workload rows (`wl_kits`), not per-row micro counts. Note that the nightly wl_kits is red on next today for
   other reasons (digest), so a baseline needs care.

d. **Part of the T = 0 debt is not the original scope.** The original brief's adopters were the wide functions. The
   23:50Z realignment note (one `Source` trait shared with scanf, the prototype's integer engine) brought the shared
   digit loop under narrow strtoul and strtod. The chain's handoff says narrow strtoul is "not an adopter: `Known`
   over a measured slice". Its +73 comes from the shared loop at ~20 instructions per digit. The design analysis 9.2
   already recorded this engine's fixed-entry overhead. These rows belong to PERF-NUM-PARSE-CURSOR's scope; the
   chain now pays for them.

## 3. Processes due for a rethink

a. **Tripwire message (E4, E8).** Report "measured, not landed: N gains (largest: ...)" separately from "no measured
   gain". Optionally tag each continuation by cause (bar, budget, host, mechanics) and count the live run's cost so
   far. Here, the wording made a converging chain look like a gainless one.

b. **Continuation-brief drafter (E7, E3).** The "(to recheck on current next)" tag compounds with each generation,
   and it lands on numbers that are not measurements. TEXT-CURSOR-3's Premise line carries it twice after "1000",
   "pillar 1", "principle 5", "464" and every table figure, which makes the line hard to read. Fix: tag once (no
   re-tag of an already tagged number) and only numbers inside measurement contexts, or move carried numbers into
   one "carried numbers" block.

c. **Fast-track before the interface review (E3).** TEXT-CURSOR was briefed "ahead of the full design analysis",
   which reviewed its interface 34 minutes into run 1 and asked for realignment. That cost a refresh (leg 2) and
   imported the shared-engine T = 0 debt (2d). For the next fast-tracked pillar: either review the interface before
   admission (an hour of design time), or let the fast-tracked story own the interface and adapt the design to it.

d. **No stop rule on an iterate-until-bar loop (E4).** Compare owe #440 (STATIC-MALLOC-REALLOC-KEY-3): "landed at no
   net cost ... -> theme done; otherwise stop and bring the trade-off to the owner". TEXT-CURSOR has no equivalent.
   Every continuation also re-chains four stacked stories (EBC-ONE-ENGINE-LINT, PERF-NUM-PARSE-CURSOR,
   PERF-SPAN-CURSOR, PRINTF-LITERAL-SPAN-2) and owes #438 and #472. The branch is 31 files, +1826/-292, over two
   unlanded stacked branches, so the cost of drift grows with each leg.

e. **Start-up row as a blocker (E1).** The chain's handoff step 5 makes startup_kinstr_c +2.2% (kernel instructions)
   a pre-landing item. The same row showed +2395 with a 9% head spread in EBC-CONST-LITERALS (#10592), and the digest
   carries a SYSTEMIC alert (startup_instr_c red in 12 stories in 3 days). Before the agent spends a leg on it, judge
   it against that row's measured spread.

## 4. Cost vs gain

- **Cost:** 3 runs, 4 legs, $30.46 for runs 1-2 plus the live run, 6.8 agent-hours. 0 failure reds. One leg was
  rework from the mid-run interface realignment (3c). One continuation was caused by the host reclaim (1).
- **Gain:** **measured, not landed.** Tails cut 98.6-99.8% on every wide adopter (table in 1). wcslen_4000 is 8.5x
  lower. One `Source` trait is shared by scanf, the integer engine and the search engines, the base pillar 1's
  adopters need. The wide vector scanner is under D-4.74 (ruling #10548).
- **Price still open:** T = 0 +23..+76 on 9 rows (3 bench rows), and start-up +2.2% (possibly noise, 3e).
- **Trajectory:** wcscmp T = 0 went 272 -> 141 -> 114 -> 100 -> 93 within run 2. The steps shrink (-131, -27, -14,
  -7); the gap to next is 34. The handoff's next step (a bulk seek hook, ~5 instructions per unit against 12-14) is
  estimated to take about 25 off wcschr's 3-unit head (104 -> ~79; next 68). That is an estimate, not a measure. On
  this evidence, one more leg probably does not bring every row to next. The export-entry frame (6 pushes and pops)
  and the shared digit loop are separate costs.

## 5. Recommendation: continue with a named change

1. **Give TEXT-CURSOR-3 a stop rule now** (coordinator note). Finish the seek hook (handoff step 1), which is
   systemic, in the cursor, and lowers every search row, plus the digit-loop step (step 2), then measure. If every
   T = 0 row and bench row is <= next, land. Otherwise hand back with the residual table and land under the owner's
   12-09 rule: each remaining row is a `cost` impact entry owned by a named stacked story, with an owe on landing.
   No TEXT-CURSOR-4 for T = 0 alone.
2. **Judge "overall" on real workloads.** Before landing, compare the wl_kits rows on next and on the head. A real
   workload that gets slower blocks landing; per-row micro counts in the residual do not.
3. **Assign the residuals by scope:** narrow strtoul and strtod (and bench strtod_c) to PERF-NUM-PARSE-CURSOR, which
   adopts this exact engine; strtok_r, strsep and wcsspn to PERF-SPAN-CURSOR; wcscmp, wcschr, wcsstr and wcscoll to
   PERF-WIDE-CURSOR (owe #472). The owner's systemic rule then holds: the residual is closed in the shared engine by
   its adopter story, never per function.
4. **startup_kinstr_c:** judge it against the row's measured spread (3e); do not chase it in this chain unless it
   is outside that spread.
5. **Process fixes** 3a (tripwire wording) and 3b (drafter tags) are small ops stories. Neither blocks this chain.

## Sources read

`state/GOALS.md`; `LOG.md` tail; `ops status`, `ops owes`, `ops digest` (06:54Z); `ops log` of the three members;
the three briefs; `handoff/reports/TEXT-CURSOR.json` and `TEXT-CURSOR-2.json`, and `handoff/TEXT-CURSOR.md`, on the
chain's branches; ops/tripwire.py (gain rule); the design analysis sections 3 (pillar 1, its review of TEXT-CURSOR's interface), 9.2
and 10 on next `07bdbe9f9`. No code was changed.
