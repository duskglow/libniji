# REVIEW-TEXT-CURSOR handoff

Branch `task/review-text-cursor` (from next `07bdbe9f9`); planning run, no code. The review is in
`plan/reviews/REVIEW-TEXT-CURSOR.md`.

## Result

The chain TEXT-CURSOR is not a rabbit hole yet. The gain is measured but not landed: wide tails are cut 98.6-99.8%,
for example wcscmp at 4000 units 40059 -> 93. It is blocked by a T = 0 "no worse than next on every row" bar. That
bar has no stop rule, and it is stricter than the owner's 12-09T05:53Z rule (a regression may land when another
story is known to fix it) and the design analysis (strtol +67 accepted until the adopter closes it). Flag #10753
(challenge) sent at review time, while TEXT-CURSOR-3 was running on the chain's third build host (run 2 was on
kanon, which went back to Aqours).

## Decisions in force

None made here. The recommendations wait for the coordinator and the owner:
- a stop rule for TEXT-CURSOR-3: after the seek hook and the digit-loop step, land or hand back with a residual
  table; residuals go to the stacked adopter stories as cost entries with owes; no TEXT-CURSOR-4 for T = 0 alone;
- judge "overall" by the wl_kits real-workload rows (note: nightly wl_kits is red on next today for other reasons);
- tripwire wording "measured, not landed" (ops story);
- continuation-drafter tags compound (ops story).

## Open questions

- The landing bar: settled by the coordinator under the owner's 12-09 rule (#10753); no owner ruling needed.
- Whether startup_kinstr_c +2.2% lies within that row's spread (9% head spread seen in #10592).

## What not to redo

The member logs, reports and handoff numbers are summarised in the review's section 1. They come from TEXT-CURSOR-2
`8ead60961` on next `1ff4cfa16`.

## Exact next step

Done by the coordinator at 06:58Z: stop rule accepted under the owner's 12-09 rule (#10753) and sent to
TEXT-CURSOR-3. Left: the wl_kits judgement at its landing, and the two ops fixes (tripwire wording,
drafter tags) if the coordinator briefs them.
