# LAYOUT-TRACE-MEASURED handoff (docs/plans/LAYOUT-JITTER.md design B)

Branch `task/layout-trace-measured-3` (= `-2` + the review fix CR-LAYOUT-TRACE-MEASURED-2-R1), from next 73f10066a, not
merged with next (no merge was briefed; -2 found it merges without conflicts). Decision D-X.1005 (in force; ruling #13225 accepted: the LAYOUT-JITTER allowance ends with this
story, and #4347's no-waiver rule applies to a change's own windows again).

## What changed

* `tools/hottext/dyn_link.sh`: the one link of a dynamic probe program (crtbeginS.o/crtendS.o). hot_text_products.rs
  and `ldso_trace.sh` both use it, so the traced program is the measured one, run through its exit.
* Coverage check in every `cargo xtask so` (ldso_trace.sh, rewritten in -3 for the review): `trace_set` wraps
  run_traced for the four traces whose names lay an image out and records `<image> <program> <args>` from the
  arguments it runs; the required rows are `tools/hottext/dyn_rows.txt`, which hot_text_products.rs also reads for the modes it
  counts (it replaced the `DYN_PROBE_MODES` const: the build reading the test's source broke the product cache key,
  gate ltm3-gate, and that source is not keyed on purpose). Each `traced` row must be run as `./page_faults <mode>`
  in ld.so and libc.so.6; an `untraced` row needs a reason (today `locale`, `tool`; finding #13228) and fails once
  traced; no row `true` fails. The `__cxa_finalize` guard is unchanged. Plants (handoff/LAYOUT-TRACE-MEASURED-3-plants.txt):
  a trace pointed at libs3, `locale` marked traced, a probe linked without crtbeginS.o, the reasons-scan filter.
* -3 also: the DYN_TRUE_BOUND comment states the bound and its evidence once; dyn_link.sh's header no longer lists
  callers; repo.rs's two scan filters are one function `reads_symbols` (Repo::load no longer grows; review note 3).
* `tools/hottext/probes/p_shell.c` (getopt_long, heap growth, fopen/fileno/getc/fclose, statfs, ...), tier `tool`.
* `DYN_TRUE_BOUND` =46/44 -> =45/41; `layout/traced-keys.d/LAYOUT-TRACE-MEASURED.tsv` (60 keys new to dyn-true).
* `xtask/src/affected/repo.rs`: traced-set reason fragments are kept out of the csys reference scan.
* Release note `docs/release-notes.d/LAYOUT-TRACE-MEASURED-2.md`.

## Measured (shiki sh3, Haswell-EP; base 73f10066a clean, then head; jobs ltm2-base-counts2, ltm2-head-counts3)

| | base | head |
|---|---|---|
| hot_text_products, fast: DYN_TRUE / TRUE / locale / tool / localtime / fork child | 46 / 10 / 68 / 73 / 41 / 5 | 45 / 10 / 67 / 72 / 41 / 5 |
| DYN_TRUE release (gate7 on keke, full profile) | 44 (the exact row) | 41 |
| dynamic `true`, libc.so.6 executable windows (3 runs, identical) | 7: 3 bins, exit path 0x270000 0x2a0000 0x3b0000, .plt.got | 3: 2 bins, .plt.got |
| ls / sed / bash `--version`, C and en (3 runs each, identical) | 25,25 / 25,24 / 21,21 | 23,23 / 23,23 / 14,14 |
| exit functions in libc-so/layout-bins.tsv | absent | bin 0, signature dyn-true |
| libc.so.6 plan windows/bound changed | dyn-tool 4/2, dyn-true 2/1, forkmt(-parent) 3/1, localtime 2/2, mktime 1/0, strings 0/0, tool 4/2 | 3/2, 2/2, 2/1, 3/2, 0/0, 1/0, 3/2 |

The plan's localtime and strings estimates rose by 1 window each; no measured row moved (localtime 41 both). The
static plan line is identical. Pad sweep (earlier run, scratch patch): every start-up row unchanged at three sizes.

**#13227 attributed (by address range):** the 13 libc.so.6 windows at 0x80000-0x180000 were the fault map's own error.
It ran `env` under perf and took any path ending in `libc.so.6` from env's exec on, so the host C library's faults
while `env` ran were read as libniji offsets. Matching the products' libc.so.6 path exactly (and the latest mapping
of an address) leaves the counts above. Per-object probe faults under perf: base 56 (libc.so.6 20, ld.so 10), head 51
(16, 9). The harness reads 46 -> 45: a different environment (no setarch, relay); not chased.

**Allowance pay-back:** no `LAYOUT-JITTER` allowance line was ever recorded in hot_text_bounds.tsv (merge base and
current next are identical in that file; its three 12-16 commits only lowered rows). Nothing to pay back; every row
above is level or lower.

## This run (-3): jobs on 645567d31 (mei s1)

* `layout-trace-measured-3-ltm3-gate2`: direct gate green (15 suites, 3388 passed; FULL is the train's: the
  traced-keys fragment is no path the selection knows). The same trace set as -2, so no layout moved: dynamic true 45
  (exact bound), locale 67, tool 72 on this Skylake-SP host.
* `layout-trace-measured-3-ltm3-plants3`: 4 plants, 4 CAUGHT (handoff/LAYOUT-TRACE-MEASURED-3-plants.txt).
* Final head (this handoff commit, synced once): the same gate and plants rerun as `layout-trace-measured-3-ltm3-gate3`
  and `layout-trace-measured-3-ltm3-plants4` (precheck judges a job by the synced content; gate2/plants3 ran before the
  handoff commit).
* Superseded: `ltm3-plants` (3 plants caught, before the rows file), `ltm3-gate` (red: the products build read
  hot_text_products.rs outside the product cache key, the reason dyn_rows.txt exists), `ltm3-plants2` (same tree), `ltm3-gate2` and `ltm3-plants3` (green, on 645567d31, before the handoff commit).

## Open / next

* Known gap: the dynamic `locale` and `tool` rows (DYN_RATIO/locale, DYN_RATIO/tool) are not traced as dynamic
  programs (`untraced` in dyn_rows.txt, #13228): other changes can still move their pages. Tracing them changes libc.so.6's
  layout, so it needs its own base/head counts.
* Follow-up (review note 1, not done): the PIE-against-the-products link still has copies (xtask bench build.rs,
  tools/deb niji-gcc and check scripts, crates/ld dlclose/dlopen_concurrent tests); and dyn_link.sh reads `${CC:-cc}`
  in two processes (`cargo xtask so`, `cargo test`), so a CC set in only one gives the trace and the test different
  links. A product-link primitive with an explicit compiler would fix both.
* Out of scope, owed separately: localtime ratio rows over their bound in base and head (#13258).
* Follow-up (not this branch, #13261): give `tools/hottext/faultmap.py` the dynamic mode of plan section 5 with exact
  object-path matching, so stories stop hand-writing fault maps (this run's tool: scratch `fmap2.py`).
