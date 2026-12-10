# STARTUP-ALIGN-16: start-up text that is no exported entry keeps 16 bytes

Branch `task/startup-align-16`. Head: see the hand-back (this note is committed with it).

## What is in force

- D-4.33 amended in its record (`records/decisions/D-4/D-4.33.toml`), with the owner's words (#9954).
- One rule, `xtask/src/bins.rs` `lower_startup` / `startup_only` / `STARTUP_ALIGN` = 16, applied in
  `xtask/src/hottext.rs` `plan_bins` before the window-bin plan (so the planner packs with 16) and placed with
  `objcopy --set-section-alignment` (`Placement.align`; a bin's first member still gets the 64 KiB start).
- A member qualifies when: only whole-process `page_faults` modes count it (no measured phase, i.e. no mode
  with a `.pre` warm-up), its section holds no global/weak default/protected FUNC/IFUNC with a C name
  (`hottext::lowerable_sections`), and its object has a `.comment` (a compiler made it; `csys/src/machine/*.S`
  stays at 64 because hand-written code may align a label inside a function past 16).
- Guards: `align::check` (FN-ALIGN-EXPORTS, end of every `cargo xtask so`) holds exported entries to 64;
  unit test `bins::tests::startup_text_that_is_no_exported_entry_keeps_16_bytes`.

## Numbers

Release products, Zen 1 class host (keke), WINDOW-BIN-BYTES report, next (base-so) vs this branch (gate-2):

| bin | modes | bytes before | headroom before | bytes after | headroom after |
|---|---|---|---|---|---|
| 0 | all (head bin, budget 64512) | 64328 | 184 | 64200 | 312 |
| 1 | fork, localtime, mktime, rebind | 61564 | 3972 | 60620 | 4916 |
| 2 | locale, strings, tool | 65473 | 63 | 63937 | 1599 |
| 3 | float | 51294 | 14242 | 51294 | 14242 |

92 start-up sections (99840 bytes) are lowered; windows per mode unchanged (true 1, locale 2, tool 2, ...).
All 15 hot_text_products COUNT lines (start-up page faults per mode, dynamic empty main instructions 137514,
syscalls) are identical before and after. The brief expected about +4 KB: most of the 5.8 KB padding sits in front
of exported entries, which keep 64 under the ruling.

## Open / not done

- No product-level "headroom floor" was added: a floor on headroom turns unrelated start-up growth red, which
  is the failure this story removes. The revert-to-64 plant is caught by the rule's unit test instead.
- The `.comment` (compiler-made) condition is not planted.
- Plants: revert-to-64 caught by the unit test (plants-3, -4); entry-lowered needs `layout:traced` (the tool builds
  ordinary plants ungrouped, where no section is lowered: it survived in plants-4 for that reason), rerun as plants-5.

## Exact next step

Read plants-5 (entry-lowered must be CAUGHT by the align check); then the Skylake-SP start-up counts and the timing
of the start-up rows (cbench_startup) on a booked timing host, next vs this branch, both not run here.
