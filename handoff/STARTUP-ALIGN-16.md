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

See `handoff/reports/STARTUP-ALIGN-16.json` (release window report before/after, faults).

## Open / not done

- No product-level "headroom floor" was added: a floor on headroom turns unrelated start-up growth red, which
  is the failure this story removes. The revert-to-64 plant is caught by the rule's unit test instead.
- The `.comment` (compiler-made) condition is not planted.

## Exact next step

See the hand-back's RULING NEEDED / INFORMATIONAL lines.
