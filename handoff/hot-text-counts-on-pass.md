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
* Gate log: ~/logs/hot-text-counts-on-pass-gate.log on mei.

## Premise note
The numbers already reached the gate log on a pass (COST-TEST-COUNTS `COUNT` lines, and the layout's per-bin
headroom line on every `so`). What was missing was the headroom in the COUNT lines and any near-edge warning.

## Open / next
* The per-mode window counts (`windows per mode n/budget`) must equal their budget, so "near the edge" there is the
  bins' bytes (warned). The layout WARN prints in the `so` step's output, not in the nextest summary.
* No plants: the brief names only the gate as a job.
