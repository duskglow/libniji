# LIBM-LD-HEAD-SLIM handoff

Branch `task/libm-ld-head-slim`, role mei:~/w/s1 (Skylake-SP). Decision D-10.140. Final code head c153dc0cb (gate-7, plants-4, counts-2 on it);
later commits are handoff/ only.

## What is in force
- `mathret::elem87` (crates/boundary/src/mathret.rs): one inline MXCSR read, one test (every exception masked),
  the x87 rounding direction (out-of-line `niji_machine_x87_cw_get`), the tier's `*_any_mxcsr` entry in the caller's
  MXCSR and x87 word, flags through `fpu::settle` (hw = inexact). Unmasked trap or `None`: `mathret::elem`, unchanged.
- `niji_math::wide::{exp,log,sin}_any_mxcsr`: specials + integer tiers only (no SSE, no x87 arithmetic). Rows `exp l`,
  `log l`, `sin l` of s10_math.tsv use it; `q` rows, powl and atan2l unchanged (switched envelope).
- x87 precision control (owner ruling 12-16, coordinator note 02:45Z): NOT followed, the contract stays 64 bits. The
  integer tiers round in software, so the head neither reads nor writes PC and 64 bits costs 0 instructions; following
  PC would add a read, a branch and a second rounding (more cost, so the ruling's condition fails). Tested at PC 53 in
  `math_long_double_head_keeps_the_callers_words_in_every_mode`; no differences row (no difference).
- Tests: the words test (4 directions x 7 MXCSR words x PC 64/53) and
  `math_long_double_head_delivers_an_unmasked_inexact_trap_in_every_mode` (forked child, SIGFPE per direction).
- Touched outside the brief's list: crates/rt/src/fpu.rs (`is_all_masked`), bench/ (five `_upward` rows).

## Measured (Skylake-SP; Zen 1 timing refused: keke is not timing-capable)
Counts (mei, per call, cycles / instr): base libm-ld-head-slim-counts-base, head libm-ld-head-slim-counts.
| row | base cyc | head cyc | base instr | head instr |
|---|---|---|---|---|
| expl / _upward | 302.6 / 503.0 | 258.8 / 260.2 | 596.9 / 653.7 | 494.8 / 495.9 |
| logl / _upward | 241.5 / 470.6 | 202.6 / 203.2 | 540.8 / 597.4 | 438.5 / 439.5 |
| sinl / _upward | 278.7 / 493.5 | 234.5 / 234.5 | 623.8 / 680.4 | 569.7 / 570.7 |
| powl / _upward | 645.8 / 875.2 | 649.1 / 880.3 | 1439.8 / 1495.4 | 1439.7 / 1495.5 |
| atan2l / _upward | 415.9 / 445.4 | 415.8 / 444.8 | 736.2 / 792.4 | 736.2 / 792.3 |

Timing (mei booked #203, staged base a60fbf43e vs head 177c80812, `--compare --runs 5`, ns per call, median):
| row | base | head | glibc |
|---|---|---|---|
| expl / _upward | 88.70 / 167.28 | 75.92 / 86.28 | 54.5 / 54.7 |
| logl / _upward | 69.78 / 138.33 | 58.91 / 59.33 | 25.1 / 24.8 |
| sinl / _upward | 81.65 / 144.40 | 68.66 / 68.68 | 158.7 / 158.6 |
| powl / _upward | 189.30 / 256.65 | 190.19 / 258.27 | 285.0 / 284.2 |
| atan2l / _upward | 121.96 / 130.50 | 122.00 / 130.40 | 51.5 / 51.6 |

powl +0.5% / +0.6% (both counts cycles and time, non-overlapping ranges) with identical instructions and uops
(1654.9 vs 1654.2) for code this branch does not touch: the text moved by 0x940 bytes (64-byte alignment and sizes of
every common function unchanged, data and rodata at the same addresses), which changes address bits 5-9 (the
Skylake DSB set index). RULING asked: land with it as placement, or not (the brief says land only at or under base).

## Not done / open
- Zen 1 timing: `ops timing-book keke 40 --story LIBM-LD-HEAD-SLIM ...` refused ("keke is not timing-capable").
- powl and atan2l keep the switched envelope in directed modes (D-10.140 names why). Next: prove `wide_int::arc`'s
  f64 seeds for directed rounding (atan2l), split pow's exact-power head from `Mp` (powl).
- Inline `fnstcw` would save the call per x87 head; fpregs.rs permits only D-X.44's templates (ruling).

## Exact next step
Coordinator: the powl ruling. If yes, the branch is ready (JOBS: gate-7, plants-4, counts-2, time-head-2; base evidence counts-base, time-base-2; gate-6 on 90646ca2b passed every test, red only on static private-paths in the report json, fixed; plants-3 on 38dbaaeb1, mathret.rs unchanged since; gate-5 on 38dbaaeb1 passed every test, red only on clippy expect() in the new test, fixed in 90646ca2b).
