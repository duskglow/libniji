# LAYOUT-TRACE-MEASURED handoff (docs/plans/LAYOUT-JITTER.md design B)

Branch `task/layout-trace-measured-2` (= `task/layout-trace-measured` + prose), from next 73f10066a; it merges into
current next without conflicts (next has since gained the plan document and a one-line change in
hot_text_products.rs). Decision D-X.1005 (in force; ruling #13225 accepted: the LAYOUT-JITTER allowance ends with this
story, and #4347's no-waiver rule applies to a change's own windows again).

## What changed (code unchanged since f831cf8d8)

* `tools/hottext/dyn_link.sh`: the one link of a dynamic probe program (crtbeginS.o/crtendS.o). hot_text_products.rs
  and `ldso_trace.sh` both use it, so the traced program is the measured one, run through its exit.
* Coverage check in every `cargo xtask so`: fails by name when the dynamic start-up row's program is missing from a
  trace set, or the libc.so.6 trace never ran `__cxa_finalize`.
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

## Open / next

* Follow-up (not this branch): give `tools/hottext/faultmap.py` the dynamic mode of plan section 5 with exact
  object-path matching, so stories stop hand-writing fault maps (this run's tool: scratch `fmap2.py`).
