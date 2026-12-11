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

## Next step

None if the jobs are green. Jobs and numbers: the report.
