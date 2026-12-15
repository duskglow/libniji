# REVIEW-LOCALE-FILES-TRUST: independent review of the LOCALE-FILES-TRUST chain

Reviewer: independent review agent; no stake in the chain. Written 2026-12-15, while LOCALE-FILES-TRUST-9
(merge only) was running.

**Verdict: not a rabbit hole in content. Continue with named changes.** The trust code converged in five review
rounds and has been approved on merit since 09:36Z (round 5). After that, the cost was integration and process:
release-layout bin packing, two CI conflicts, and merge legs that repeated the next-keeper's work. Land -9. Then
route the debts the chain leaves (below) instead of opening a tenth leg for them.

## What the chain is

TF-5 of TRUSTED-FILES-DESIGN (D-X.253; owner rulings R1-R6, 12-12). It applies the shared trust verdict to the
locale archive, the per-locale category files and LOCPATH files. An ignored file takes the not-installed path:
setlocale returns NULL. The first brief is Size S: "Proof: archive mode 0666, bad magic, offsets out of range ...;
Cost: setlocale rows, user instructions".

## Where the money went (runs table, read only)

| Leg(s) | What | Cost | Agent-h | Red | Content red? |
|---|---|---|---|---|---|
| -1 (2 legs) | first cut, its own verdict copy | $1.25 | 1.3 | stale plants label; then CR r1 CHANGES (5 blocking) | r1: yes (design, FIFO hang, tests) |
| -2 | shared `open_judged`, O_NONBLOCK | $2.08 | 1.7 | `verify: job ... other content` on an INCOMPLETE hand-back | no: INCOMPLETE by design |
| -3 | umask-dependent fixtures, niji-ld edge | $1.84 | 2.3 | CR r2 CHANGES (2 blocking) | yes (debug flag never set, test hit the wrong function) |
| -4 | one report sequence, LD_DEBUG=trust | $1.14 | 1.4 | CR r3 CHANGES (3 blocking) | yes (inverted name, eager /proc/self/environ read) |
| -5 | merge next, one `judge_file` | $0.97 | 0.3 | CR r4 text only (approved); CI RED release-profile start-up check | yes (the chain grew the start-up "tool" window 2 -> 3) |
| -6 (4 legs) | fit the release layout: planner `spread` in xtask/src/bins.rs | $4.57 | 3.4 | stale gate/so9 labels on a PENDING JOBS hand-back | no: process |
| -7 | rerun -6's jobs | $0.40 | 1.5 | CR r5 text only (approved); CI CONFLICT | no (CONFLICT is excluded) |
| -8 | merge next (trusted.rs) | $0.51 | 2.0 | gate red only on next's own empty-main bound (finished); CI CONFLICT | no |
| -9 | merge next (reload.rs, s23_time_symbols.rs) | running | 0.7 | | |
| **total** | | **$12.76** | **14.5** | 6 counted | **4 content** |

By kind: trust code and its review rounds (-1 to -5) cost $7.28 (57%). Release-layout fitting (-6, -7) cost $4.97
(39%). Merges (-8, -9) cost $0.51 or more (4%). Agent-hours are wall time of a run, gate waits included; I did not
split them further.

The review rounds converged. Round 1's blockers were real and significant: the change did not use the shared
helper, a FIFO at a locale path hung setlocale, and the tests had gaps. Round 2 found real defects (the debug
flag was never set; a test exercised the zone reader's function instead of the locale reader's). Round 3 found
real but small problems (an inverted name, an eager environ read). Rounds 4 and 5 found text only, and the
coordinator approved both. That is the normal shape of convergence, not a spiral.

## Premises that look false

1. **"6 reds that were not INCOMPLETE hand-backs by design" (tripwire, this brief).** LFT-2 handed back
   `INCOMPLETE:`. Its red reason, `verify: job locale-files-trust-2-plants ... tested content different`, does
   not start with `verify: incomplete hand-back`, so `NOT_FAILURE_REDS` (ops/tripwire.py:53) counts it. LFT-6's
   red is the stale-label check on a `PENDING JOBS:` hand-back. Real failure reds: 4 (r1, r2, r3, the CI
   release-step red).
2. **"No measured gain recorded in runs.impact."** This is literally true, but it is the wrong lens here:
   - The only measured row (-6/-7: "windows counted by mode tool, 3 -> 2", kind `perf`) repairs a regression the
     chain itself caused at -5. It is a `cost` fix-forward, not a gain. The tripwire showed "1 measured gain" at
     07:56Z and 09:32Z and "none" from 11:46Z on, because -6/-7 were superseded and -8 reported `none`. The count
     flipped with bookkeeping, not with the work.
   - The chain's gain is security and correctness: locale files that group or others can write, files with the
     wrong owner, and malformed files are ignored and reported; a FIFO at a locale path no longer hangs
     setlocale (next still opens locale files with `O_RDONLY | O_CLOEXEC` only, crates/boundary/src/locale.rs:163
     and :188). Tests and plants prove these: the plant files on the branch are LOCALE-FILES-TRUST{,-3,-4,-5,-7}
     and the -7 rerun caught 2 of 2. Counters cannot show them. `runs.impact` has no place for a plant-proven correctness gain, so every trust-boundary chain will
     trip the "no gain" wording whatever it achieves (owner 12-09 FILE TRUST BOUNDARIES is exactly this kind of
     work).
3. **The first brief's "Size: S" and its "Cost: setlocale rows".** After nine runs the setlocale counts have
   never been taken. The area handoff says "no setlocale before/after counts". The -5 CI red shows the accept
   path did grow start-up text. Owner R2 ("+720 kernel instructions ... accepted, and measured here") expects a
   number. The cost is paid by every process that calls setlocale, and it is unknown, not zero (thread core
   principle 3).
4. **LOCALE-START-FOOTPRINT's `Stacks-on: LOCALE-FILES-TRUST-3`.** The branch it names is four continuations
   stale. Its hold was re-pointed four times and it never started (owe #695 covers the hold mechanics).

## Processes due for a rethink

1. **Duplicate CI-conflict handling: merge_only.py legs against next-keeper requests (E3; its own item).** The
   routing in ops/conflicts.py sends a CI CONFLICT to the next-keeper first. If the answer is
   `resolved <head> gate 0`, the story goes back into CI with its review kept. Any other answer drafts a developer
   continuation. Here, the coordinator submitted a merge-only continuation (tools/merge_only.py) 6 minutes after
   request #151 (-8, 09:45Z) and 3 minutes after #157 (-9, 12:04Z). Each continuation closed the open request
   ("continuation took over"), but the next-keeper did the merge anyway both times. It pushed a8d7247a8 to -7's
   branch (#154, 10:37Z), so -8 had to be told mid-run to drop its own merge. Its 2.0 agent-h produced a merge
   "identical to the next-keeper resolution" (coordinator, 11:57Z). #158 (12:03Z) says the next-keeper had already
   resolved -8's conflict before -9 was admitted. The cost: two continuations, two stories in the chain count, and
   about 2.7 agent-h for work the keeper path already does.
   **Fix (recommended):**
   - merge_only.py refuses while the story has an open next-keeper conflict request. It may run only after the
     keeper answers something other than `resolved ... gate 0`, or after a stated time-out with no answer.
   - The dispatcher stops closing an open request when a continuation is submitted; it refuses the submit instead,
     naming the request.
   - The next-keeper stops work on a request once it is closed. Today it finished and pushed after closure.
   - A merge-only continuation's red does not add to the tripwire's story count when the keeper path was
     available.
2. **Byte-budget layout bounds pull tooling work into product stories (E1, E2).** A trust check on the locale
   accept path pushed the start-up "tool" group 257 B over bin 2. Fixing that cost four legs and $4.57. It ended
   in a change to the bin planner (xtask/src/bins.rs `spread`) shipped inside a locale-trust branch, together
   with a `black_box` register-allocation trick for code size (r5 note 4). Neither has a D-X row (r5 note 3).
   This breaks "one change per branch". It also means a planner rule that affects every layout lands without its
   own review, recorded only as a ruling inside a story report. When a story trips a layout bin bound by a few
   hundred bytes, the planner question should go to its own tooling story (or a ruling) at once, not into the
   product story's refresh legs.
3. **Local fixes ahead of the systemic one (principle 5).** -3 set fixture modes by hand in about ten places
   (r2 note 5 flagged it). BUILD-MODES-NOT-UMASK then fixed the same cause in shared helpers, which produced
   -8's conflict and -9. The same pattern is open in the trust code itself. Two report builders remain
   (`boundary::trusted::report_ignored` and `trust_report::report_refused`). The /proc/self/environ read loop
   exists twice (exec_stack.rs and trust_report.rs). The reason text `b"malformed"` is spelled twice. These were
   carried as notes through rounds 3, 4 and 5 and are owed nowhere.
4. **Parallel trust stories on one set of files.** LOADER-FILES-TRUST, LOADER-CACHE-SONAME, TRUST-MSEAL,
   EXECSTACK-AND-ZONE-REPORT, BUILD-MODES-NOT-UMASK and this chain all edited boundary/src/trusted.rs,
   ld/trusted.rs, trust_report.rs or the locale fixtures within the same 24 hours. Each landing forced a merge
   leg on the others: two conflicts here, and three inherited by TRUST-MSEAL-3 (#158). The owner ruled on this
   cause on 12-15 (#12816, after this review started): one writer per shared code area, enforced by the dispatcher
   (ONE-WRITER-PER-AREA). This chain is the evidence for that ruling. Nothing more is needed here beyond making
   sure LOCALE-START-FOOTPRINT and the TRUST-MSEAL continuation start only after -9 lands, as they are held now.

## Cost vs gain

- Cost: $12.76 and 14.5 agent-hours over 9 runs and 13 legs, all within about 17 hours of wall time. About
  $5.5 (43%) was not trust work: layout fitting and merges.
- Gain: **verified, not measured in counters.** Tests and caught plants prove two things. First, locale files
  that fail the trust verdict are ignored and reported, with an LD_DEBUG=trust line. Second, a FIFO at a locale
  path no longer hangs setlocale (a libniji defect on next today). The gain is unlanded, so none of it ships until
  -9 lands.
- Cost side, unmeasured: setlocale and en_US dynamic-start instructions and faults. Without them nobody can say
  the chain keeps the ratchet (principle 4).
- Stopping now would throw away approved code and leave next with the FIFO hang and with locale files outside
  the trust rule. Two waiting stories would also stay blocked (TRUST-MSEAL continuation, owe #703;
  LOCALE-START-FOOTPRINT).

## Recommendation

**Continue with named changes:**

1. Land LOCALE-FILES-TRUST-9 as merge only. Do not reopen review notes in it.
2. After it lands, take the counts the first brief asked for: setlocale (C and en_US.UTF-8) and the en_US dynamic
   start, user and kernel instructions and faults, with next before the landing as the base. Either brief this
   as a small measurement story or make it LOCALE-START-FOOTPRINT's base step (re-point its Stacks-on, which is
   stale). Record the result as the chain's cost or impact row.
3. Route the carried notes as one follow-up story (owe it now). The items: one report builder, one environ read,
   `Reason::Malformed.name()` for the locale reject, a D-X row for the planner `spread` rule, a test of the
   failure path of `spread()` and of `tie`, and the `black_box` code-size trick replaced or documented as a
   layout dependency.
4. Fix the double handling of CI conflicts (process item 1). The owner ruled 12-15 that the tripwire stays as
   it is, so the red classification (`NOT_FAILURE_REDS` missing LFT-2's INCOMPLETE hand-back) and the gain lens
   in premise 2 are recorded for information only. No tripwire change is recommended.

## Backlog rows (debts this chain leaves; owed nowhere at review time)

| Row | What | Why | Proposed home |
|---|---|---|---|
| B1 | setlocale (C, en_US.UTF-8) and en_US dynamic-start counts: user and kernel instructions, faults; base = next before -9 lands, head = after | first brief's Cost section and owner R2 ask for it; paid by every process that calls setlocale; never taken in 9 runs | small measurement story, or LOCALE-START-FOOTPRINT's base step (re-point its stale Stacks-on) |
| B2 | one report builder: `boundary::trusted::report_ignored` folded into `trust_report::report_refused` | two builders of one record shape; carried in review rounds 3, 4 and 5 | trust follow-up story (after -9 lands; one writer per area) |
| B3 | one /proc/self/environ read loop (ld/exec_stack.rs `log_acceptance` and `trust_report::debug_asks_trust`) | duplicate idiom; rounds 3, 4 and 5 | same story as B2 |
| B4 | locale reject uses `Reason::Malformed.name()`, not the literal `b"malformed"`; trust_open.rs error text names `open_judged` | second spelling of a reason; half-done rename; rounds 4 and 5 | same story as B2 |
| B5 | D-X row for the bin planner's `spread` rule; tests of its failure path and of `tie` | a planner rule for every layout landed inside a locale branch with no decision record; r5 notes 1-3 | tooling story |
| B6 | the `black_box` code-size trick in boundary/src/trusted.rs: replace, or record it as a layout dependency | best-effort hint that a compiler update can undo silently; r5 note 4 | same story as B5 |
| B7 | duplicate CI-conflict handling fix (process item 1) | about 2.7 agent-h and two chain stories in this chain alone | ops story |
