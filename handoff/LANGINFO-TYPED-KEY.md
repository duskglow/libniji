# LANGINFO-TYPED-KEY: handoff

Branch `task/langinfo-typed-key-2` (continues `task/langinfo-typed-key`), head: see the report (`handoff/reports/LANGINFO-TYPED-KEY-2.json`).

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

Third session (LANGINFO-TYPED-KEY-2, branch `task/langinfo-typed-key-2`, origin/next 6aa4a10f6 merged): the
strptime_iso regression was codegen in `Scan::walk` (time/parse.rs), the only function on that path whose code
changed. (1) The `%b` arm copied four `[Key; 12]` arrays into its `flat_map` closure: `walk`'s frame grew from 0x268
to 0x428 bytes; it now takes `&'static` references (4 pointers, as the 4 indices before). (2) Register allocation
still put spills and reloads around the conversion dispatch (+23 instructions per call); the `%a` and `%b` name
searches are now `#[inline(never)]` methods (`day_name`, `month_name`), so they no longer share `walk`'s registers.
Behaviour unchanged (codegen only: no plant; the four inherited plants rerun on the final head). An `#[inline]`
`Time::string` was tried for strftime_c, did not change it (1075.0) and was reverted (4d621d9eb).
LOCAL(codegen of one function): no type-level rule; the other key-array uses already pass references.

## Jobs (shiki, role sh4)

Final head: see the report. Release products (`cargo xtask bench --stage`, profile release) for the merge base
(`langinfo-typed-key-2-base`, kind baseline, from a clean worktree at origin/next) and each head (`-head1`..`-head4`,
build); counted tables `-counts-base2`, `-counts-head4` (`--no-build --staged --counters-only`, cbench_time +
cbench_locale). On the final head: `-precheck` GREEN, `-gate`, `-plants` (4/4 caught), `-counts` (in the role). Superseded: `-counts-base` (bad flag),
`-counts-head1`, `-counts-head2` (older heads). Staged trees and perf scripts: shiki
/mnt/zram/claude/LANGINFO-TYPED-KEY-2/ and ~/work/LANGINFO-TYPED-KEY-2/ (ucount.sh: user-mode instructions of one
row, ASLR off).

## Counts (release products; user-mode instructions per call, exact, 3 identical runs; 7M calls per row)

| build | strptime_iso | strftime_c |
|---|---|---|
| merge base 6aa4a10f6 | 1275.0 | 1073.0 |
| head1 (merged branch, no fix) | 1302.0 (+27.0) | 1075.0 (+2.0) |
| head2 (key arrays by reference) | 1298.0 (+23.0) | 1075.0 |
| head3 (+ inline Time::string; reverted) | 1293.0 | 1075.0 |
| head4 = final (+ name searches out of line) | 1262.0 (-13.0, -1.0%) | 1075.0 (+2.0, +0.19%) |

The counted table (`niji_instr` is user+kernel: rows drift +0.1..+0.5 when the host is busy) flagged
newlocale_free, iconv_utf8_ascii_translit_4k, fnmatch_casefold_en_32, strftime_names_en_us, strftime_iso,
localtime_r_utc, mktime_new_york, gmtime_r; their user-mode totals differ by under 0.001 instructions per call:
equal. Remaining worse row: strftime_c +2.0, the run-time category check of `Time::string` (out of line, one
`D_T_FMT` read per `%c`).

## Next step

1. Land if the gate and plants are green (strptime_iso better than the base; strftime_c +2.0 open, below).
2. strftime_c +2.0 (follow-up): fold the category check into the index bound in `Locale::langinfo_string_in`
   (index = key bits minus the category's `number << 16`, so a key of another category falls past the table and
   reads as no item), keeping `one_category_reads_take_only_their_keys` and retargeting plant
   `in-category-unguarded`; measure with ucount.sh on strftime_c.
