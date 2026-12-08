# COST-TEST-COUNTS handoff

Branch `task/cost-test-counts`, head 9d715f370 (on origin/next 1a87f7fb5).

## Done
- `crates/core/tests/support/skip_note.rs`: `measured(msg)` writes `COUNT <binary>: <msg>` to stderr and to the
  file `NIJI_SKIP_LOG` names, the same way `skipped` writes `SKIPPED` lines. This reuses the existing file that
  `cargo xtask nextest` already collects; no second mechanism.
- `xtask/src/nextest.rs`: the report after nextest lists the COUNT lines after the SKIPPED ones. Each run now has
  its own skip log (`target/niji-skips-<pid>.log`, removed after it is reported). Before, every crate step of
  `affected --run` running side by side emptied one shared file when it started, so lines from steps already
  running could be lost.
- These tests now record their numbers on a pass: heap_foreign_pair_cost (which pass it ran in), every
  hot_text_products `check_ratio`, the dynamic start system-call counts, the dynamic empty main's instruction
  ratio (now with its bound), and the fork child against FORK_BOUND. The lines are in `target/affected.log`
  (search for `COUNT `).
- PAIR_BOUND 2100 -> 1662: the gate read 1620 in the first pass and 1629 with the exports interposed (Skylake-SP
  host), plus 2%.

## Decisions in force
- #160 is out of scope (coordinator answer to #9218): hot_text_products.rs still has 15 bound consts, not only
  FORK_BOUND, so step 3's condition was false. Moving all of them to one keyed table is owed as its own story.

## Open
- PAIR_BOUND was calibrated on a Zen 1 host (1911 / 2063, 2026-11-20). Today's numbers come only from Skylake-SP.
  If a Zen 1 CI pass reads more than 1662, the COUNT line in its log now shows the number. The fix then is one
  bound per host class, not raising the bound blindly.
- The gate's COUNT lines show non-blocking FAULT-COUNT ratios above their bounds on this host (D-X.136 reports,
  which nextest hid before): setlocale + printf 1129 against a bound of 1103, dynamic locale 1657 against 1410,
  dynamic tool 1672 against 1440.

## Next step
None for this story beyond landing. Plants: `handoff/COST-TEST-COUNTS-plants.txt`.
