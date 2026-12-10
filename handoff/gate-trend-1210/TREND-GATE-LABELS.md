# TREND-GATE-LABELS: the story gate trend counts only gate jobs

Id: TREND-GATE-LABELS
Kind: ops
Priority: 60
Size: S
Host: -
Model: opus
Effort: medium
BUDGET: 60 tool calls / 120k
Premise: GATE-TREND-1210 found that ops/trend.py's "story gate jobs" filter (kind named, label regex `gate`) counted 131
jobs over 12-07..10. 11 of them are not gates: plants, lint and xtask jobs of stories whose names contain "gate"
(gate-variant-build-overlap-3-plants, gate-host-quiet-3-lint, gate-variant-build-overlap-3-xtask, ...), median 4.3
min. The story plants filter (`plant`) has the same shape. The effect on the median is small (19.5 with all 131, 20.7
without the 11, job wall), but the anchor comparison should count only what it names.

## The change
1. Match the gate and plants jobs by what the job ran, not a substring of the story name. Use the jobrun kind if
   recorded; otherwise a label suffix such as `-gate`, `-gate<N>`, `-gate-<N>`, checked against the last 14 days of
   labels. List every label the new filter drops or adds.
2. Test in tests/test_trend.py: a story named gate-* with a -plants job is not counted as a gate.
3. The 7-day medians before and after the change, both metrics.

**Deliverable:** the ops change and its test; the before/after medians in the PR.
**JOBS:** none (ops suite).
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
