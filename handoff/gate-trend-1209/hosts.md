# Host key for docs/plans/GATE-TREND-1209.md

* G (CI gate host): mei
* H1: keke
* H2: shiki

Work files here: decomp.txt (per-day mix, step medians), trains-load.txt (per-train nextest wall with load, psi, slots, temperature), pertest.txt (per-test ratios, new tests), story-plants.txt (story gate and plants splits). scripts/ regenerates them: ext.py runs on the gate host over ~/logs; the others read ops.db read-only and the extracted per-test file (not committed; 680k lines).
