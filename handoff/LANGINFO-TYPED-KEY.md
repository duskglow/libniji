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

## State at refresh (first session, 94 calls)

Head `5ef6a0d9c` pushed. Role shiki:~/w/sh5 synced to it. Jobs started on that head (shiki):
`langinfo-typed-key-precheck3` (kind test), `langinfo-typed-key-gate3`, `langinfo-typed-key-plants3`
(`--dir /mnt/zram/claude/LANGINFO-TYPED-KEY/plants-3`), `langinfo-typed-key-counts3`.
Baseline: `langinfo-typed-key-counts-base` (kind baseline, merge base 9c7cc445d, clean, rc 0); its table is
saved at shiki `~/work/LANGINFO-TYPED-KEY/base-counters.tsv` (the run`s own copy is overwritten by later runs).
SUPERSEDED (for the hand-back): `langinfo-typed-key-precheck` (red: legacy named `locale::Tab`),
`langinfo-typed-key-gate`/`-plants`/`-counts` (killed, older head), `langinfo-typed-key-precheck2` (red: localedef
tests used `Category::item`), `langinfo-typed-key-gate2`/`-plants2`/`-counts2` (killed, older head).

## Next step

1. `ssh shiki ~/bin/jobwait langinfo-typed-key-precheck3 langinfo-typed-key-gate3 langinfo-typed-key-plants3 langinfo-typed-key-counts3`
   (repeat on exit 3). Fix any red, commit, push, rerun the affected jobs.
2. Counts: compare shiki `~/work/LANGINFO-TYPED-KEY/base-counters.tsv` with `~/w/sh5/target/niji/bench/counters.tsv`
   (columns niji_instr, spread) for every cbench_locale and cbench_time row. Bar: no row worse. Paths touched per
   call: `nl_langinfo` (table, decode, slow), strftime/strptime `Time` view reads, strfmon `Conventions::of`.
3. Write `handoff/reports/LANGINFO-TYPED-KEY.json`, push, `ops handback-check LANGINFO-TYPED-KEY --head <sha> --jobs
   "<labels>"`, hand back with JOBS: shiki:langinfo-typed-key-gate3, shiki:langinfo-typed-key-plants3,
   shiki:langinfo-typed-key-counts3 (and the baseline).
