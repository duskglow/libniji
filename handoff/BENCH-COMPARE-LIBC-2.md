# BENCH-COMPARE-LIBC-2: continuation of BENCH-COMPARE-LIBC (re-verification only)

Branch `task/bench-compare-libc-2` (same code as `task/bench-compare-libc`); head: see the hand-back. Decision D-X.206.
The change, results and open items are in handoff/BENCH-COMPARE-LIBC.md; nothing in them changed.

## What this run did
- Step 0 on the inherited head 68f3e6e37 (keke, role n1): `cargo xtask clippy` rc 0, `cargo xtask static` rc 0.
- The red on the previous hand-back was a stale label: bench-compare-libc-table3 ran before the last bench.rs commit
  (abf00f21e). Its replacement bench-compare-libc-table4 ran on 68f3e6e37 and ended rc 0.
- Every commit after abf00f21e (23:38Z) touches handoff/ only. bench-compare-libc-gate3 (start 00:22Z, rc 0) and
  bench-compare-libc-plants3 (start 00:22Z, 13/13 CAUGHT) therefore tested the same code as this head; none rerun.

## Decisions in force
- libc linked by path under libniji's own loader (D-27.16 makes the loader ignore DT_RPATH/DT_RUNPATH for libc.so.6).
- Do not retry RUNPATH or LD_LIBRARY_PATH.

## Open
- Ruling #9495 (open): timing-host (staged) runs leave the dynamic column empty; recommendation unchanged (a follow-up
  story where `bench --stage` rewrites PT_INTERP for a destination path given at stage time).

## Next step
Land. Nothing else is left on this story.
