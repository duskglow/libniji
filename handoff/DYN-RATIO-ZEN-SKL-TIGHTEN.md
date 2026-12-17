# DYN-RATIO-ZEN-SKL-TIGHTEN

branch: task/dyn-ratio-zen-skl-tighten (run 2: task/dyn-ratio-zen-skl-tighten-2), base next fecc8bb95 (no code or table change; this note and the reports only).

## Zen 1 (keke, AMD EPYC 7551): measured, within 10%, row unchanged
The test itself (`init_dynamic_empty_main_stays_within_its_instruction_bound`) on next fecc8bb95, three passes per
profile, every pass identical (user instructions; the host C library 95,828):
- fast: ratio 12570 (120,449 user instructions) against the row's 13467: 6.66% under -> stays.
- release: ratio 11578 (110,942 user instructions) against the row's 12278: 5.70% under -> stays.
Jobs: keke:dyn-ratio-zen-skl-tighten-counts-zen (direct test, `--repeat 3` per profile, all green),
keke:dyn-ratio-zen-skl-tighten-ratio-zen (the same test with `--nocapture`, which prints the ratio).
How to read the numbers: `affected --run` keeps a passing test's COUNT line only when it is near the edge, so use
`cargo xtask nextest --test hot_text_products -E 'test(init_dynamic_empty_main_stays_within_its_instruction_bound)' -- --nocapture`
after `cargo xtask so` (with NIJI_FULL_PROFILE=1 for release).

## Skylake-SP (mei, Platinum 8151): measured (run 2), within 10%, row unchanged
The same test on next fecc8bb95 (mei:~/w/s2, approved by #13400), three passes per profile, every pass identical
(the host C library 101,501 user instructions):
- fast: ratio 11885 (120,631 user instructions) against the row's 13182: 9.84% under -> stays (tighten below 11864).
- release: ratio 10949 (111,125 user instructions) against the row's 12093: 9.46% under -> stays (tighten below 10884).
So the review's "more than 10% under" (#13339) does not hold on current next: both profiles sit just inside 10%.
Job: mei:dyn-ratio-zen-skl-tighten-2-ratio-skl (ratio.sh: `cargo xtask so` then the test with `--nocapture`, release
then fast, three passes each; rc 0). Clippy and static on the inherited head: clean.

## Outcome
No table or code change: every row of this story is within 10% of what next measures. Nothing left to do here.
A further start-up gain of about 220 user instructions (fast) or 660 (release) puts Skylake-SP past 10%; the test then asks for it.

## Also seen (informational; coordinator: owe #800 (#13410), not chased)
On Zen 1, the near-edge lines print negative headroom for `init_first_localtime_r*` (1452 of 1259 fast, 1355 of 1259
release, page-fault ratio) and the tests still pass. These rows may be non-blocking on this class; not investigated.
