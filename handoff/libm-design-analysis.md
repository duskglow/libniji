# LIBM-DESIGN-ANALYSIS handoff

Branch `task/libm-design-analysis`, base `origin/next` 70c0bf170. Deliverable: `docs/plans/LIBM-DESIGN-ANALYSIS.md`
(contract, dependency graph, four candidate designs, measurements, recommended design, migration, owner decisions).
Prototype sources (not product code): `handoff/libm-design-analysis/proto/`.

## Result in one paragraph

The owner's premise holds for long double and for the code base's shape, not for float/double speed. The long
double 100-1170x rows are compositions (hyperbolics, pow, cbrt, hypot, specials, complex) that call `mp` directly
(`crates/math/src/wide.rs:366,503,776-866`) although their cores (expl, logl, expm1l, log1pl) have quick tiers. The
recommended design (d) is one core layer per precision, heads that compose cores, one rounding test valid in every
mode with no MXCSR read, roundsd-imm reductions, and `mp` as the single last tier. Measured on keke (Zen 1): sinhl
42,278 → 209 instr, expl 582 → 176, and every double/float prototype costs the same in RU as in RN (pow_upward 853 →
149.5). Accuracy: 6.8·10^7 samples over 4 modes, 0 wrong; exhaustive float RN/RU sweeps, 0 wrong.

## Jobs (keke, all rc 0)

- `libm-design-analysis-counts`: first counts (SUPERSEDED for counts: `-fno-builtin` made the prototypes call
  `fabs`) plus the 10^6-per-cell accuracy check (valid: same source, and the flag does not change results).
- `libm-design-analysis-counts-2`: the counts in the document (prototypes built with builtins).
- `libm-design-analysis-exh`: exhaustive expf/logf/sinf, RN and RU.
- `libm-design-analysis-niji`: `cargo xtask so` at the base, then the same harness against libniji's `libm.so.6`.

Scripts: `{counts,counts2,exh,niji}.sh` in the story work directory on keke (installed by `jobrun --script`).

## Decisions in force

None taken: every design choice is in the document's section 7 as an owner decision with a recommendation.

## Open questions

- Owner decisions 1-8 (document section 7).
- RD/RZ exhaustive float sweeps not run (needed before design (a) is claimed for a float function).
- SSE2 (Ivy Bridge class) builds of the prototypes not counted; x87-ending rows (expl, sinhl) need a timing row
  before M3 lands (instructions mislead for x87).

## Do not redo

- The pack's per-row ratios were reproduced in one harness (libniji and stock within 1-3 instr of cbench).
- The four prototype defects of document section 4.4 (directed-mode reduction, sin bound, pow bound, unnormalised
  double-double) are fixed in the handoff copy.

## Exact next step

Owner reads section 7. If (d) is adopted: brief M1 (long double hyperbolics onto the existing expm1l/log1pl tiers),
then M2 (powl), each as one story that retires an `mp` common path in `wide.rs`.
