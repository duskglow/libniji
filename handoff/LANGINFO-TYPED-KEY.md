# LANGINFO-TYPED-KEY: handoff

Branch `task/langinfo-typed-key`, head: see the report (`handoff/reports/LANGINFO-TYPED-KEY.json`).

## What changed

A locale item is read outside the locale module (`crates/core/src/locale/`, the record module of memo-sites) only
through `locale::key::Key` (D-7.26). Only that module can make a key from a category and an index (`Key::of` is
`pub(super)`, the field is private); outside it a key is one of the named items in `key.rs` or `Key::nl_item(i32)`,
the `nl_item` a C interface was given.

Routes closed (each has a `compile_fail` example in `locale/key.rs`):

| Route | Now |
|---|---|
| `Locale::item` / `string` / `item_parsed` (were `pub(crate)`) | private to the locale module |
| `Locale::langinfo(cat, index)` / `langinfo_string` | take a `Key` |
| `Locale::table(cat)` -> `Tab::get`/`len` | `Tab` is private; `table` returns an opaque `ItemTable` (`same`, and handed back to `LocaleView::new`'s `reuse`) |
| `Locale::data(cat)` -> `Category::item`/`word`/`string` | `pub(super)` in `file.rs` (the locale module) |
| `LocaleView::entry(number, index)`, `Answers::get(number, index)` | take a `Key` |
| `TimeNames::item(i)` | private (the named accessors remain) |
| `lctime::Time::string(usize)`, `month(base, m)`, `format(usize, ..)` | take keys; `lctime::ABDAY`.. are `Key`s / `[Key; N]` re-exported from `locale::key` |

Callers changed: boundary `nl_langinfo` (table path, decode path, slow path: the name item is `Key::locale_name`),
`localeconv`'s `lconv_words` (key list, `key::LCONV_CHARS`), `rpmatch` (`key::YESEXPR`/`NOEXPR`);
`monetary::Conventions::of` (keys; its `LC_NUMERIC` fallback is now the record's `decimal_point()`, the same
string); `time::lctime::Time` and its users in `time/format.rs`, `time/parse.rs`, `time/fast.rs` (unchanged
call shape); `legacy` (`table`/`data` identity only, unchanged source); fuzz target `locale.rs`; tests
`time/format.rs::time_names_equal_the_item_reads` (now compares the named accessors against `langinfo` on the
uninterned locale, all 40 names), `locale/view.rs::answer_table_matches_entries`, `s23_strptime_engine.rs`.
The generated `builtin_items.rs` record type `R` is `pub(super)` (generator `xtask/src/langinfo.rs`).
memo-sites rows for `monetary.rs` and `lctime.rs` now name `langinfo`/`langinfo_string` with a LOCAL reason.

## Not closed (informational)

- `Category::bytes()` (the whole mapped file) stays public: legacy and intl use its address for identity and
  hashing. Reading items from it means re-parsing the file by hand; narrowing it to an address accessor is a small
  follow-up if wanted.
- `Key::nl_item` accepts any `i32`: it is the C entry, so a caller can still name any item by number. memo-sites
  keeps listing `.langinfo(` / `.langinfo_string(` calls outside the locale module.
- `compile_fail` doctests run in `cargo test --doc` (the workspace test / CI train); the plants run them directly.

Also changed: the localedef crate (`niji-locale`) gets `items::Items`, a reader of a compiled category file by item
number over `Category::bytes()`, for its tests that compare its output with the reference item by item
(`tests/reference.rs`, `tests/prog.rs`; call sites unchanged: rustc takes the trait method when the inherent one is
not accessible). An independent oracle of the file format; the library route stays closed.


Second session: `Locale::langinfo_in(cat, key)` / `langinfo_string_in(cat, key)`: a read in a category the caller
names (a constant there, so no category decode per item; a key of another category reads as no item). `lctime::Time`
uses them: counts4 had shown strftime_c +7.9 and strptime_iso +19.9 instructions from the per-item decode. memo-sites
matches the two new names as raw-item reads (`xtask/src/memos.rs`; the lctime rows renamed). Test
`locale::tests::one_category_reads_take_only_their_keys`; plant `in-category-unguarded`.

## Jobs (shiki, role sh5)

Final head: see the report. Baseline `langinfo-typed-key-counts-base` (kind baseline, merge base 9c7cc445d; table
kept at shiki `~/work/LANGINFO-TYPED-KEY/base-counters.tsv`). Final: `langinfo-typed-key-precheck5`,
`-plants5`, `-counts5`, `-gate6`. Superseded: precheck/2/3 (red: compile errors in test code, fixed in
5ff168eb6), precheck4 (red: short labels only), gate/2/3/5, plants/2/3/4, counts/2/3/4 (older heads), gate4
(red: counts4 relinked target/niji while the gate tested; run the gate and counts one after the other in a role).

## Counts (counts5, head d55c7ec37, vs the merge-base baseline; instructions per call)

51 cbench_locale/cbench_time rows: 19 better, 25 equal, 7 worse. strptime_iso 1328.6 -> 1353.3 (+24.7, +1.9%):
BAR NOT MET. strftime_c 1074.1 -> 1076.0 (+1.9; +7.9 before langinfo_in). Five rows +0.1 (strcasecmp_c_16/_256,
towctrans_tolower_utf8, iswalpha_utf8, localtime_r_posix_rule: paths this change does not touch). nl_langinfo,
nl_langinfo_l, localeconv, strftime_iso, strftime_names_en_us equal or better. Tables: shiki
~/work/LANGINFO-TYPED-KEY/base-counters.tsv and head5-counters.tsv.

strptime_iso cause not found: langinfo_in made it worse (+19.9 -> +24.7) while it helped strftime_c, so it is not
the per-item category decode. The only parse.rs change is the month-name path (month(&b, m)), which an ISO format
should not reach. Candidates: inlining or layout of time/parse.rs and time/fast.rs around Time (now holds &Locale
and calls through Key), or the Time::format(Key, Option<Key>) reads. Measure with
`cargo xtask bench --compare --counters cbench_time` alone (about 15 min) and a perf annotate of strptime_iso.

## Next step

1. gate6 result (started 20:37 on d55c7ec37; superseded gate5 was killed for the sync).
2. Find and remove the strptime_iso +24.7, then rerun counts, plants and gate one after the other (gate and counts
   NOT at the same time in one role: counts relinks target/niji).
