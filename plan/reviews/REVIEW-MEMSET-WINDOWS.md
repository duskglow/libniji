# REVIEW-MEMSET-WINDOWS: independent review of the MEMSET-WINDOWS chain

Trigger: the rabbit-hole tripwire, 2026-12-12T11:06Z. The chain had 5 stories, 4 runs (6 legs), $11.74, 4.3 agent-hours,
4 continuations, 2 failure reds and "no measured gain in runs.impact".

**Verdict: not a rabbit hole. Continue with one named change.** The scope never grew and the code is done: the gate
and plants are green and the Ivy Bridge final-build A/B is done. One 3-minute Skylake-SP timing run is left. Every
red and almost every continuation came from scheduling and hand-back mechanics, not from the memset problem. The
risk now is that MEMSET-WINDOWS-5 repeats MEMSET-WINDOWS-4: an agent session waiting on a timing window on the one
Skylake-SP host, which is also the CI host. Run the 3 minutes without an agent waiting, then finish or close.

## 1. Premise check (the tripwire's numbers)

Checked against the runs table (read-only) and each member's log:

| Run | Story | Legs | Cost | Hours | What it did | How it ended |
|---|---|---|---|---|---|---|
| 1 | MEMSET-WINDOWS | 3 | $7.26 | 1.96 | Hot and cold sweeps on Ivy Bridge and Skylake-SP; challenge #10601 (the hot leads reverse cold); implementation (`cpu::FillWindow`, fold.S window and gap words); gate; 6 plants | red: hand-edited train-owned view (mechanics) |
| 2 | MEMSET-WINDOWS-2 | 1 | $0.58 | 0.10 | Restored the view; DO NOT LAND (owner 12-11: releases first) | red: "verify: incomplete" (by design) |
| 3 | MEMSET-WINDOWS-3 | 1 | $1.00 | 0.24 | Nothing. Submitted by the dispatcher after the chain was stopped by design; the coordinator told it to hand back with no work and no jobs | red: "no jobs named" (mechanics) |
| 4 | MEMSET-WINDOWS-4 | 1 | $2.90 | 2.02 | Ivy Bridge final-build A/B (31 rounds, new/base 0.986-1.015: unchanged, as designed); a plant message fixed; Skylake-SP booking pending about 1 h, then cancelled | red: "verify: incomplete" (by design) |
| | **Total** | 6 | $11.74 | 4.32 | | |

- **The cost, hours and red counts are right.** The two "failure" reds are a hand-edited train-owned view and a
  `JOBS: none` hand-back that the coordinator had asked for. Neither is the memset change; MEMSET-WINDOWS-5's own
  brief says the same.
- **"No measured gain" holds only under the tripwire's rule.** Run 1 recorded two `perf` entries with
  `measured: true` (Skylake-SP, probe kernels, all placements, 11 rounds):
  - 1,280-2,559 B: vector fill takes 0.56-0.92 of rep stosb's time (worst placement 0.92).
  - 36,864 B-1 MiB: vector fill takes 0.43-0.76 of rep stosb's time (worst placement 0.76).

  The tripwire skips them because MEMSET-WINDOWS is superseded (#10281: a continuation re-measures what carries
  forward). Runs 2-4 never carried them forward; they recorded only their own leg (`none`). The right description:
  **the gain is measured on probe kernels and not yet confirmed in the final build on the class it targets; it is
  not absent.** Nothing about the gain is measured on real workloads: flag #10583 found no memset size histogram of
  real programs. How often programs hit these sizes is unknown.
- Hours: about 1 of the 4.3 agent-hours was an agent waiting on a timing booking that never started (run 4, booking
  pending 04:11-05:14Z). That wait also paused CI 04:42-05:14Z with 4 stories queued (FRICTION 21). That cost is
  outside the chain's $11.74.

## 2. Premises that look false

1. **MEMSET-WINDOWS-5's premise line is unreadable.** Every carried number has the marker
   "(to recheck on current next)" four times, e.g. "FILL_ERMS_MIN = 1,280 (to recheck on current next) (to recheck on
   current next) (to recheck on current next) (to recheck on current next)". The cause is `mark_numbers` in
   tools/draft_continuation.py. It is not idempotent: each continuation marks the numbers again, markers included.
   The fix is in that function, not a cleanup of each brief.
2. **"Two leads, both measured: the lower threshold looks better at about 2,048", in the original brief.** Run 1
   found that this lead and the 36-262 KiB lead were cache-hot artifacts on Ivy Bridge: cold, rep stosb wins.
   Challenge #10601 was accepted, and Ivy Bridge stays at 1,280. The continuations still carry the old wording, marked
   only "to recheck". The finding settles that lead for Ivy Bridge, and Skylake-SP's bound moved to 2,560, not 2,048.
   The handoff says this, but the premise line does not.
3. **"Check the wl_percall memset size histograms", in the original brief.** These do not exist (#10583).
   validation/percall/memset_sizes.c is a per-call instruction spec at fixed sizes. So the bounds were set by the
   #10601 rule ("not slower at any placement, hot or cold"), not by where programs' sizes fall. That is a sound
   rule, but the "where programs' sizes fall" part of the bar was never met and should not be claimed.
4. **The memcpy third lead (Skylake-SP start 4,096 against 5-6 KiB).** Run 1 measured a hot tie at 4,608, not 5-6 KiB.
   An older paired-cycles record has rep at 0.90 of vector time at 4 KiB, and cold copy is not measured. The branch
   has no memcpy code. This lead is not part of what MEMSET-WINDOWS-5 must finish.

## 3. Processes due for a rethink

1. **An agent session must not wait on a timing window on the CI host (E1, E3).** Only one host has the targeted
   class (Skylake-SP: ERMS + AVX2 + AVX-512F, no FSRM), and it is the CI host. No `timing_class:` setting exists,
   so a booking cannot move to another host. BOOKING-PRIORITY-3 (live 10:12Z) stops a waiting booking from pausing
   CI. It does not make a priority-48 booking start while the host carries story jobs and trains. MEMSET-WINDOWS-5
   as briefed ("only runs the remaining 3-minute Skylake-SP measurement under that fixed booking") can therefore
   repeat run 4: an Opus session idles, the run hands back INCOMPLETE, and the chain grows by another link. Better:
   run the staged kit in a window that already exists (the ops window or a gap between trains), with no agent
   waiting on it, using either:
   - a `timing` job started by whoever holds that window; or
   - `Park: 1` on the brief (§7), if parking covers booking waits.

   Then admit a short leg that only reads the table and finishes.
2. **Continuations drop inherited impact entries (E3, E4).** The tripwire's rule (a superseded run's gain does not
   count) is right. But continuation briefs do not ask the run to carry forward, or re-mark, the parent's measured
   entries. So a chain that measured a gain in leg 1 and then waits on verification reports "no measured gain" to
   the tripwire. That produced this review's trigger wording. Either:
   - continuation briefs say "carry the parent's impact entries forward, `measured` as they stand, and say what is
     still unconfirmed"; or
   - the tripwire shows superseded gains as "measured, not landed" instead of "none".
3. **A chain stopped by design still produced a run and a red (E3).** MEMSET-WINDOWS-3 was submitted with actor
   `dispatcher` 30 min after the coordinator closed the chain as "DO NOT LAND by design (releases first); follow-up
   owed". It cost $1.00 and a red for no work. The red came from the `JOBS: none` check (ops/handback.py
   `jobs_problems`), which honoured the brief's Kind and not the coordinator's note. I did not trace which path
   submitted it: the draft pass's docstring says nothing is submitted. Owed: find that path. A chain the coordinator
   stops by design should get no automatic continuation, and a coordinator "no work, no jobs" note should not turn
   into a red.
4. **Releases-first stops and timing on the CI host compound.** Two of the four runs (2 and 3) exist only because
   the owner's releases-first ruling arrived mid-chain, and the continuation machinery then kept spawning links.
   The ruling was right. Its cost came from the chain staying "live" (auto-continued and held). It should have been
   parked once, with one owe (#464 already exists).

## 4. Cost vs gain

- **Cost:** $11.74, 4.32 agent-hours, 6 legs, 4 reds (0 caused by the change), plus about 30 min of CI paused
  (FRICTION 21).
- **Productive share:** run 1 ($7.26: both sweeps, the hot-vs-cold rule that kept a wrong Ivy Bridge change out,
  the implementation, gate and plants) and the Ivy Bridge A/B in run 4. About $8-9.
- **Overhead:** about $3 (run 3 entirely, most of run 2, and run 4's hour of waiting).
- **Gain:** measured on probe kernels and estimated for the final build. On Skylake-SP class only:
  - worst placement 0.92 at 1,280-2,559 B;
  - worst placement 0.76 at 36,864 B-1 MiB.

  Every other class is unchanged (measured on Ivy Bridge, final build, 0.999-1.001 mean per placement). Weight in
  real programs: unknown (no size histogram). The class is server parts without FSRM.
- **Left to finish:** one 3-minute A/B with the staged kit, then a gate and plants on current next. About $1-3 if no
  session waits on the window.

Spending about $2 more to bank a measured, reversible, single-class kernel gain whose code is done is worth it.
Spending another unbounded wait-leg is not.

## 5. Recommendation

**Continue with a named change, and set a stop rule.**

1. Do not admit MEMSET-WINDOWS-5 to wait on a booking. In an existing quiet window on the Skylake-SP host, run the
   staged kit (run.sh skylakesp 31, about 3 min; the handoff on task/memset-windows-4 has the exact command and the
   expected sha1s) without an agent waiting. Then admit MEMSET-WINDOWS-5, rescoped to:
   - read the table with ab.py against the pass rule already in the handoff;
   - rebase-check, gate and plants on current next;
   - hand back COMPLETE, carrying run 1's impact entries forward with the final-build numbers.
2. **Stop rule:**
   - If the A/B fails at any row, close the chain unlanded. Record the negative result in the saturation register.
     Do not re-sweep: the FillWindow structure has no value without the Skylake-SP class.
   - If no quiet window comes by owe #464's date (12-14), close unlanded, keep the branch and the kit, and record the
     reason.
3. Take the memcpy Skylake-SP start (4,096 vs 4,608) out of this chain. The same run's copy rows may decide it for
   free, but any change is a new story.
4. Fix the shared causes as ops work, not inside this chain:
   - make `mark_numbers` idempotent;
   - carry impact entries forward in continuations, or show superseded gains as "measured, not landed";
   - send no automatic continuation for a chain stopped by design.
