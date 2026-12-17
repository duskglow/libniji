# DYN-RATIO-ZEN-SKL-TIGHTEN

branch: task/dyn-ratio-zen-skl-tighten, base next fecc8bb95 (no code or table change; this note and the report only).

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

## Skylake-SP (mei, Platinum 8151): NOT measured
Only keke was admitted. The coordinator approved mei:~/w/s2 (#13400), but the classifier refused the sync + jobrun
command (see the report's `refused`). The row 13182/12093 is unchecked on current next.

## Next step
On a mei role: sync, run `ratio.sh <role>` (in the agent scratch; the commands above) as a jobrun job, and tighten the Skylake-SP
row only if a profile reads more than 10% under (fast < 11864, release < 10884). Use measured + 5 and add a history
line in its block, as in the Zen 1 and Haswell-EP rows.

## Also seen (informational)
On Zen 1, the near-edge lines print negative headroom for `init_first_localtime_r*` (1452 of 1259 fast, 1355 of 1259
release, page-fault ratio) and the tests still pass. These rows may be non-blocking on this class; not investigated.
