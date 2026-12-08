# CI-INSTR-COUNT-ONE-PASS: a counted run counts one pass per row, not the seven timing rounds

Kind: bench tooling (bench/c, xtask)
Size: M
Premise: with CBENCH_COUNTERS=1 each row counts "over all of its rounds" (bench/c/cbench_counters.h). The rows'
`MEASURE` runs 7 rounds of `iters` (bench/c/cbench_hot.c), so a counted run costs as much as a timing run:
cbench_hot 54.6 s (libniji) on the Skylake-SP host, uncounted 58.1 s (CI-GATE-TREND-CAUSE). Instructions per call do
not need 7 x iters. A one-time cost amortised over 1 x iters instead of 7 x iters adds well under 0.01
instructions per call at iters >= 200k.

## The change
When counters are on, run one round per row (or a fixed count), and divide in `ctr_end` by the iterations actually
counted. Timing runs are unchanged.

## Proof
Measure first: for every row with an instruction limit, the count before and after with `--counters-only
--count-runs 3`, on the instr host. Each must stay within the limits' tolerance, max(2, 2%). A row that moves more
keeps 7 rounds and is named. Then the counters step time; expected about 6/7 off what remains.

RULING NEEDED only if a limited row's count moves beyond its tolerance.
