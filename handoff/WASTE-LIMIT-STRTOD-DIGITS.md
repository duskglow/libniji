# WASTE-LIMIT-STRTOD-DIGITS handoff

Branch: task/waste-limit-strtod-digits (based on origin/next 2072023). The limit change is commit 65f16a5d9.

What I did: in `bench/waste/limits.tsv`, row `run strtod_digits` changed from 51.1 to 63.07. No other row and no code changed.

Evidence (shiki, role sh4, NIJI_FULL_PROFILE=1 release products of origin/next 2072023, `cargo xtask waste-counts`):
- jobs `waste-limit-strtod-digits-base` (1 count) and `-base2` (2 counts), kind baseline: 63.07 per unit in all
  three (per call 266823.0 / 266834.0 at T = 4000 and 6321573.5 / 6321584.5 at T = 100000). Spread: 0.00 per unit,
  so the limit has no headroom (the judge's own +0.5 +2% slack still applies).
- job `waste-limit-strtod-digits-counts` (kind counts) on the head: `waste-counts` and
  `precheck --only waste-counts` (NIJI_WASTE_CACHE=0) green: 39 tail, 5 run and 9 locked rows within their limits.

Decisions in force: release products set bounds (developer-flow §11). The 51.1 came from fast-profile counts
(handoff/TEXT-CURSOR.md). The reference is 8.00 per unit, so the row is 7.9x the reference on release. The limit
still catches the re-read failure the row was made for (TEXT-CURSOR's mutant: 272992.6 per unit).

Open question: release products cost 23% more per digit than fast-profile products did (51.07 against 63.07).
Fast profile is normally the slower one (GOT reads), so this gap is unexplained. Not profiled here (brief: smallest
fix). A performance story could profile it with validation/wl_percall.sh.

Next step: none for this story; the branch lands.
