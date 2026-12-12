# EBC-DERIVE-ONCE: locale and CPU facts through a record built once

Branch `task/ebc-derive-once` (see the report for the head). Pillar 3 of EFFICIENT-BY-CONSTRUCTION.

## What changed
- `crates/core/src/locale/facts.rs`: `Facts`, derived per category in `Locale::with` (setlocale, newlocale):
  LC_NUMERIC radix, separator, grouping (moved there from three `Locale` fields), the wide radix and separator
  words; LC_TIME the strings' encoding, `eras`, `alt_digits`. `Facts::C` / `Facts::C_UTF8` are constants, checked
  against the derivation by `builtin_facts_are_the_derived_ones`, so the start builds nothing.
- Adopters: strptime (`parse::strptime` set-up), strftime (its per-call `OnceCell<(Encoding, Encoding)>` removed),
  wcstod/wcstol wide radix and separator (boundary), wide scanf (core), printf's `I` digits (`Locale::outdigit`).
- Visibility: `Locale::item`, `string`, `item_parsed` are `pub(crate)` in `niji`. A raw read from another crate fails:
  `error[E0624]: method `item` is private --> fuzz_targets/locale.rs:67:25` (seen in precheck's fuzz-check on this
  branch before the harness moved to `langinfo`; plant `raw-item-compile` shows it for boundary). The C interfaces
  that return an item itself use `Locale::langinfo` / `langinfo_string`.
- `cargo xtask static` check `memo-sites` (`xtask/src/memos.rs`, list `bench/waste/memo-sites.tsv`): a new
  `*Memo`/`*Cache` type, memo static, `OnceCell`/`OnceLock`/`Lazy*`, or raw item read outside a record module
  (`crates/core/src/locale/`, `crates/boundary/src/cpu.rs`) is red without a row. Baseline 40 rows: 12 types,
  4 statics, 13 once, 11 raw-item. The brief's "14 types, 10 statics" came from another count; the rule is in the
  module doc.
- CpuFacts: `cpu::ready()` is empty under `runtime` (libc), whose start always calls `cpu::decide`; libm, ld.so,
  tools and tests keep the first-use decision (they have no start that decides the scan paths).

## Decisions in force
- The record is the `Locale` value itself (already Copy, built in `with`); facts are a field, not a new interned
  object, so newlocale/setlocale pay one derivation per category they load and nothing at start.
- strftime/strptime name tables stay where they are: `Locale`'s item tables (LV-3) already are a built-once record;
  the per-call cost was the derivations above, not the name lookups.
- `memo-sites` is separate from PRECHECK-WASTE-CHECKS's `measure-sites` (different key); both edit
  `static_list()` in xtask/src/main.rs (array length 47 -> 48): whichever lands second resolves that one line.

## State at hand-back (02:50Z)
- Head c3f3275cc. Jobs on it (keke): ebc-derive-once-gate2 (fuzz-check + affected --run), ebc-derive-once-plants3,
  ebc-derive-once-counts2 (cbench_time, cbench_locale, cbench_startup with --compare --counters); all were queued
  for a slot at hand-back. Superseded: ebc-derive-once-gate (head 1fc21a256: products red, WINDOW-BIN-BYTES data bin
  .data1+.bss 12296 > 12288 bytes, the facts made every Locale ~40 B bigger; c3f3275cc packs them to ~8 B),
  ebc-derive-once-plants2 (refused: a pattern matched twice), ebc-derive-once-precheck (head 572fea65c: fuzz-check
  red, fixed in 1fc21a256), ebc-derive-once-counts (killed while queued, old head).
- c3f3275cc (the repack) has not been compiled by me: gate2 is its first build.
- Exact next step if gate2 is red: read target/affected.log on the role; for a data-bin red, diff
  target/product/fast/layout-bins.tsv against next (NIJI_LAYOUT_BASE_DATA) and shrink Locale further (e.g. move
  wradix/wthousands into Bits-sized codes) rather than raising a bound. Then add an instr_limits row for
  strptime_iso from counts2 and report setlocale/newlocale and start-up rows against next.

## Open / next
- strptime after the change: see the report's impact (counts job). The rest is the parse itself (`Scan::walk`,
  `conversion`, `finish`'s civil-date maths), STRPTIME-SETUP-ONCE's part (it stacks on this branch).
- Per-call derivations seen, not moved (next adopters): `Conventions::of` (localeconv/strfmon, LC_MONETARY),
  `rpmatch` compiles YESEXPR/NOEXPR per call, `Time::eras()` parsed per `%E` conversion, `alt_digit` split per `%O`.
- The design analysis (docs/plans/EFFICIENT-BY-CONSTRUCTION-DESIGN-ANALYSIS.md) named in developer-flow §19 is not
  in the tree.

## Do not redo
- Profile (keke, Zen 1, C locale, 1M calls): libniji 4173 instr/call vs host 474; top: strptime set-up loop
  (split/take of eras and alt digits) ~63% of the 45% in `parse::strptime`, `same_codeset` 9% (LC_TIME codeset),
  `Scan::walk` 26%.
