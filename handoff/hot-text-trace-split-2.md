# HOT-TEXT-TRACE-SPLIT-2: the long layout test's four traces as tests of their own

Branch `task/hot-text-trace-split-2` (stacks on `task/hot-text-counts-on-pass-3`). Code commit be149cead; role
keke:~/w/n1 (AMD EPYC 7551, Zen 1).

## What changed
* `init_data_clusters_hold_at_every_text_phase` is the pad matrix only: the 14 padded links, `.rodata1` / `.data1`,
  the cross-pad fault equality at the `lbss` and `data` pads and `FORK_BOUND` (unchanged).
* `init_{true,locale,tool,fork}_startup_text_is_in_the_hot_group`: one test per `TRACED_STARTUP_MODES` entry. Each
  links the probe unpadded in `niji-traced-<mode>-<pid>`, runs `canon_host.sh` only for `locale` and `tool` (the
  modes that take the archive redirection), traces its mode and fails naming every libc.a function outside the hot
  group. Each prints its `traced start-up text: N functions ran ...` line. The shared helper refuses a mode not in
  `TRACED_STARTUP_MODES`.
* D-X.221 (amends D-X.165) records the split. The bounds table is unchanged: its self-test lists bound keys, not
  test names.

## Evidence (final-head jobs: `-gate2`, `-plants2`, `-counts3`)
* Gate `hot-text-trace-split-2-gate2` (keke, direct tier): rc 0, SKIPPED 0.
* Plants `hot-text-trace-split-2-plants2`: 2 of 2 CAUGHT (`handoff/HOT-TEXT-TRACE-SPLIT-2-plants.txt` holds the
  first run's results; the rerun is identical).
* Counts `hot-text-trace-split-2-counts3` (final head, idle keke): `-j 1` sums 96.3 s and 96.6 s, longest part
  24.4 s. In parallel: 33.7 s wall, longest part 25.8 s (26.2% of the old test). Against the old test's
  98.0 / 99.0 s: test-s -2%.
  Across all six new serial runs below and here, the sums are 96.3-104.0 s, at most +5.6% over the old median.
* Superseded, same test code: `-gate`, `-plants`, `-counts` and `-counts-new` ran before the role was re-synced.
  The baseline measurement had synced the pre-split file temporarily, so handback-check refuses them. Their numbers
  follow for the record.
  `setlocale-ungrouped` (the build leaves `setlocale` out of the group) is caught by the locale test, which names
  the function. `data-pad-count-moves` is caught by the pad matrix's equality check.
* Counts (keke, nextest per-test lines, same products, idle host):
  * Old test, alone, `-j 1` (`hot-text-trace-split-2-counts-old`, the pre-split file synced temporarily): 97.95 s,
    99.04 s.
  * New five tests, `-j 1` (`-counts` and `-counts-new`): sums 101.1 s and 104.0 s (pad matrix 10.8-11.9; true
    19.9-21.1; locale 22.4-24.0; tool 25.2-29.2; fork 18.8-21.6). That is +4.1% test-s (target ≤ +10%). The
    longest part is 29.2 s, 29.7% of the old test (target ≤ 35%).
  * New five tests in parallel (`-counts`, second run): 36.5 s wall, longest 30.2 s (30.6%). The `test -p niji`
    tail drops by about 62 s per pass where this test was the tail.
  * The in-gate lines are not comparable. The before gate (`hot-text-trace-split-2-before`) selected the whole
    stack (509 tests): 184.4 s and 200.6 s. The after gate (44 tests) ran the parts at 12.8-26.7 s.

## Decisions in force / not to redo
* The premise's open question (does tail wall count as the measure?) is taken as accepted because the
  coordinator submitted this brief.
* Do not compare in-gate per-test seconds across gates whose selections differ. Use the idle `-j 1` runs above.

## Open / next step
* None for this story. Land it after `task/hot-text-counts-on-pass-3` (this branch contains it).
