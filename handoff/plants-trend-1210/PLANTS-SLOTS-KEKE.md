# PLANTS-SLOTS-KEKE: plants jobs on keke get 4 CPUs; measure, then size or route them

Id: PLANTS-SLOTS-KEKE
Kind: ops
Priority: 82
Size: S
Host: -
Model: opus
Effort: high
BUDGET: 90 calls / 160k
Premise: PLANTS-TREND-1210 (handoff/plants-trend-1210.md): on 12-08..10 keke ran 37 of 102 plants jobs and 54% of the plants job-minutes (485 of 892 a day). Median job 26.3 min, against 6.2 on mei and 16.2 on shiki; 5.5 min per plant, against 1.1 and 3.3. keke's plants logs say `4 CPUs` (mei 6, shiki 12). On keke a product rebuild with the mutant takes a median of 206 s, against 92 on mei and 102 on shiki, and one boundary rebuild's `so` steps took 478 s against 205 s on mei. With more than 5 plants the auto rule runs 2 copies even on 4 CPUs; PLANTS-COPIES measured -14.5% wall there, with each baseline at 564-574 s against 377 s serial. The story mix per host differs, so part of the gap is mix: measure before changing anything.

## The change

0. Measure (decision rule first): replay one committed plants file that rebuilds products, for example
   `handoff/PTHREAD-GETATTR-STATIC-TLS-SIZE-plants.txt` or `handoff/LOADER-SMALL-PARITY-plants.txt`, at one head. Run it on a keke 4-CPU slot, on
   a keke 8-CPU slot (if the role layout allows one) and on a shiki slot. Report wall, CPU seconds and the `so` step
   lines. Rule: if the 8-CPU keke run cuts wall by 30% or more, the change is slot size; else, if shiki or mei beats
   keke-8 by 30% or more, the change is routing; else, no change and record why.
1. Slot size: give plants jobs on keke 8 CPUs (the role's slot accounting in liella-ops), keeping the total keke slot
   CPUs within the host's budget. Or routing: prefer mei and shiki for stories whose briefs plant in library crates
   with product-reading commands (the dispatcher's host choice). Smallest change first; tests in the ops suite.
2. After a week, the same table per host as in handoff/plants-trend-1210.md, before and after.

Estimate (not measured, upper bound, mix included): up to ~185 job-minutes a day if keke's plants ran at shiki's rate.

**Deliverable:** measurement table, the ops change with its tests, a LOG line, and the before/after table after a week (an owed item).
**JOBS:** the replay jobs (name them per host).
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
