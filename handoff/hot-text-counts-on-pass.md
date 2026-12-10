# HOT-TEXT-COUNTS-ON-PASS: bound tests print their headroom on a pass, the gate warns near the edge

Branch `task/hot-text-counts-on-pass` (from next ff1a0bf92). Gate: job `hot-text-counts-on-pass-gate` on mei, role s2.

## What changed
* `crates/core/tests/support/skip_note.rs`: `bounded(what, value, bound, detail)` writes one fixed line,
  `COUNT <binary>: <test> [<what>]: <value> of <bound> (headroom <n>, <p>%)[; <detail>]`. `<test>` comes from
  libtest's thread name. The percent is truncated toward zero, never rounded up, so it never shows more room than
  there is.
* `crates/core/tests/hot_text_products.rs`: every ratio bound (`check_ratio`: TRUE/LOCALE/FLOAT/TOOL/FORK/LOCALTIME*,
  DYN_RATIO/*), the dynamic start system-call bounds (calls besides openat, and openat), the dynamic empty main
  instruction ratio and the fork child across data phases use `bounded` instead of `measured`.
* `xtask/src/nextest.rs`: after the COUNT group, the summary lists every bounded count with headroom*100 < bound
  (under 1%, or over) as `WARN near the edge (under 1% headroom): <line>`. It compares the integers, not the
  printed percent.
* `xtask/src/binbudget.rs`: the layout verdict (every `cargo xtask so`) adds
  `WARN near the edge (under 1% of a 65536-byte window left): window bin N: ...` for a bin with
  0 <= headroom < 655 bytes.

## Proof
* Fixture tests: `nextest::tests::bounds_under_one_percent_headroom_are_warned_in_the_summary` (13100 of 13182 is
  warned, an over-bound line too, exactly 1% and far are not), `binbudget::tests::a_bin_within_one_percent_of_a_window_of_its_budget_is_warned`
  (head bin forced to 56 bytes left, as in trains 1164-1167), `skip_note_visible` (line format, truncation, zero bound).
* `xtask/src/affected.rs`: the `affected --run` summary (what the gate prints) ends with `WARN lines: N (...)` and
  the distinct WARN lines of every step (test `near_edge_lines_from_every_step_reach_the_summary_once`).
* Gate 1 (mei, `hot-text-counts-on-pass-gate`, head e6602db36, before the affected summary): rc 0, 2533 passed. In
  target/affected.log: 18 bounded COUNT lines, 8 WARNs, and the layout WARN for bin 0, fast
  (63916 of 64512, headroom 596). Dynamic empty main fast on this Xeon 8151: 14622 of 14864 (1.62%).
* Gate 2 (`hot-text-counts-on-pass-gate2`, head 619d7cf72): rc 0, 2534 passed; the console summary lists 10 WARN lines
  (7 counts at 0 headroom; bins 0, 6, 7). Bins 6 and 7 run no probe mode and are filled to capacity by the planner:
  recommend warning only bins with modes (ruling). After 619d7cf72: handoff/ only.

## Premise note
The numbers were already in the gate log on a pass (COST-TEST-COUNTS `COUNT` lines in affected.log, and the
layout's per-bin headroom line on every `so`). What was missing: the headroom in the COUNT lines, any near-edge
warning, and the summary did not show any of it.

## Open: RULING NEEDED
* All 8 of gate 1's WARNs are at 0 headroom. 6 are bounds set to the measured count by design ("may only go down":
  EMPTY/THREE/CLOCK_CALLS and the openat bounds, FORK_BOUND; the fast TRUE_RATIO 345 and FORK_RATIO 715 are also exactly at their bound, and I have not checked whether by design). So they
  WARN on every run and drown the drifting ones. Recommendation: mark the ratchet bounds `exact` in
  hot_text_bounds.tsv and print them as `at its ratchet` instead of WARN; keep the WARN for the tolerance bounds
  (ratios, instruction ratio, bins). Not done here: it changes the bounds file's schema.
* The per-mode window counts must equal their budget, so the near edge there is the bins' bytes (warned).
* No plants: the brief names only the gate as a job. The WARN logic has fixture tests in nextest, binbudget and affected.
