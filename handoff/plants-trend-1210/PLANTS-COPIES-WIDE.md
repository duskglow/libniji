# PLANTS-COPIES-WIDE: more than two copies on large slots

Id: PLANTS-COPIES-WIDE
Kind: tooling
Priority: 70
Size: S
Host: shiki
Model: opus
Effort: medium
BUDGET: 90 calls / 160k
Premise: PLANTS-TREND-1210 (handoff/plants-trend-1210.md): `--copies auto` runs at most 2 copies (docs/plants.md, "Copies"). On 12-08..10 the median plants job used 2.8 CPUs on average (cpu-tree/wall) and planted 6 times (p90 13). shiki's slots have 12 CPUs, and the logs show 75-92 GiB of usable RAM against 14 GiB per copy. The plant phase of 2-copy jobs with 3 or more plants was 420 job-minutes a day (all hosts). Ideal scaling would save 140 a day at 3 copies; shiki alone is about a third of that.

## The change

0. Measure (decision rule first): one plants file with 12 or more plants, at one head, on a shiki 12-CPU slot with
   `--copies 2`, `3` and `4`. Report wall, CPU seconds, peak RAM and the baseline `so` seconds per copy (each copy
   builds its own baseline until PLANTS-ONE-BASELINE lands; say which state you measured). Rule: raise the auto
   maximum to the largest n whose wall is at least 15% below n−1's, on slots of at least 4 CPUs per copy.
1. If the rule says so, `auto` picks n = min(RAM / COPY_PEAK_BYTES, CPUs / 4, plants / 3, rule's n). Update the docs'
   rule and its unit tests, plant them, and record the D- row with the measurement. Otherwise record the negative
   result in the saturation register.

**Deliverable:** the measurement table, the rule change (or the negative result), plants, docs.
**JOBS:** gate, plants, the measurement jobs.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
