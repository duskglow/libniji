# EBC-DERIVE-ONCE-2: locale facts as first-use data (continues EBC-DERIVE-ONCE)

Branch `task/ebc-derive-once-2` (stacks on `task/ebc-derive-once`; head: see the report). Pillar 3 of
EFFICIENT-BY-CONSTRUCTION. Read `handoff/EBC-DERIVE-ONCE.md` for the first leg; this page says what changed since.

## Why the last leg was red, and the fix
- Red: WINDOW-BIN-BYTES, start-up data bin .data1+.bss 12296 > 12288 bytes. The facts (wide LC_NUMERIC words, one
  byte of LC_TIME facts) were `Locale` fields, and the start-up `"C"` view (`global_locale::C`, 2952 B, written
  start-up data) embeds a `Locale`: +8 bytes. The bin is at zero headroom on next (STATIC-DATA-BIN-ROOM's story).
- Coordinator note: a derived-once record is first-use state. Done that way:
  - `Locale` is back to its size on next: only the narrow LC_NUMERIC strings stay inline (`facts::Numeric`, the
    LV-1 fields as on next), because printf/strtod read them on every call; no extra load on those paths.
  - The rest (`facts::Facts`: wide radix/separator words, LC_TIME encoding/eras/alt digits) is reached through
    `Tables` (the item-table record a locale points at), field `facts::At`: for an interned locale a pointer to a
    `facts::Cell` (two atomics, allocated with the tables in one permanent allocation) that the first reader fills
    through a `#[cold] #[inline(never)]` fill; a racing second fill stores the same words (as the view's `lconv`
    words do). The built-in `C_SET`/`C_UTF8_SET` hold packed constants (`At::Known`), so they stay read-only: an
    inline cell made `C_SET` (read at start-up) writable `.data`, which the products' layout check rejected
    (gate3: "start-up data newly lies in this section"). A locale not yet interned derives when asked, as its items do.
  - Interning (`LocaleView::new_in`) and `setlocale` derive nothing: a first version that derived at interning was
    dropped before measuring because it puts the derivation (eras, alt digits, codeset) into every localized
    program's setlocale start-up text; the earlier leg's counts job also had "mode tool: 3 windows > 2", with the
    derivation inlined into `global_locale::replace`.
- memo-sites: the scanner now reads each statement of a line (split at `{` `;` `}`): the inherited plant
  `new-memo-type` (a type after `{` on one line) survived on both legs. Baseline now 42 rows (12 type, 4 static,
  15 once, 11 raw-item); three rows renamed (better names), two added (second once on a line).
- Story ids removed from code comments (comment rule 12-11).

## Decisions in force
- Facts: first-use cell beside an interned locale's `Tables`, constants in the built-in ones (read-only); narrow
  numeric strings inline in `Locale` (hot, LV-1). Plus those of the first leg.

## State at hand-back
Code head 8ad3dd7c3 (later commits: handoff only). Jobs on mei (role s2):
- ebc-derive-once-2-plants6: 9/9 CAUGHT, rc 0 (code ca81fbd42 + the plants file; 8ad3dd7c3 changes only
  hot_text_products.rs, which no plant runs).
- ebc-derive-once-2-plants7: the same plants on 8ad3dd7c3 (the role's synced head), PENDING at hand-back.
- ebc-derive-once-2-gate5 (affected --run) and ebc-derive-once-2-counts3 (~/work/EBC-DERIVE-ONCE-2/startup.sh:
  `cargo xtask test`, NIJI_FULL_PROFILE=1 so + hot_text_products, bench --compare --counters cbench_time
  cbench_locale cbench_startup; it waits for gate5) were PENDING at hand-back.
- Superseded: gate/gate2/gate3/plants/plants2/plants3 (older heads, cancelled or red), gate4 (ca81fbd42: products
  layout green, red only init_cold_startup_functions_are_grouped: `cpu::init` is off the C library start path since
  the first leg made `cpu::ready` empty there; fixed in 8ad3dd7c3 to expect `cpu::init_with`), plants4 (eras-fact
  skipped in the plant copy), plants5, counts, counts2 (cancelled), precheck (67ef9ccc7, GREEN).
- Exact next step if gate5 or counts3 is red: read ~/w/s2/target/affected.log (gate) or ~/logs/<label>.log
  (counts: layout lines `layout: ... BROKEN`); for a start-up text window red diff target/product/fast/layout-bins.tsv
  against next. Then report strptime_iso/strftime rows against next (keke base, next 1ff4cfa16: strptime_iso 4179.1
  instr, strftime_iso 746.8, strftime_c 1075.3).

## Open / next
- Next adopters seen, not moved: `Conventions::of` (localeconv/strfmon), `rpmatch` (YESEXPR/NOEXPR per call),
  `Time::eras()` per `%E` conversion, `alt_digit` split per `%O` (could be fields of `Facts` the same way).
- STRPTIME-SETUP-ONCE stacks on this branch (the rest of strptime's cost is the parse itself).
- On keke the plant `eras-fact` survived because timefmt_products skipped ("no localedef") in the plants copy there;
  on mei the test runs (10 s). Not chased.

## Do not redo
- Deriving at interning or in `Locale::with` (start-up text; data bin). Packing the facts into `Locale` padding.
- An atomic inside the built-in `Tables` statics (they become start-up `.data`).
