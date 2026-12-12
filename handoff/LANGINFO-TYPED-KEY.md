# LANGINFO-TYPED-KEY: handoff

Branch `task/langinfo-typed-key-4` (continues `task/langinfo-typed-key-3`, `task/langinfo-typed-key-2` and `task/langinfo-typed-key`), head: see the report (`handoff/reports/LANGINFO-TYPED-KEY-4.json`).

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
| `lctime::Time::string(usize)`, `month(base, m)`, `format(usize, ..)` | take keys; `lctime::ABDAY`.. are `TimeKey`s / `[TimeKey; N]` re-exported from `locale::key` (fourth session) |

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
- `Key::nl_item` accepts any `i32`: it is the C entry, the one numbered route left (D-7.26 names it). Its guard is
  memo-sites: `.langinfo(` / `.langinfo_string(` calls outside the locale module need a listed row. A cheap
  further backstop (review note 1, not done): memo-sites also matching `nl_item(` outside crates/boundary/src/locale.rs.
- `compile_fail` doctests run in `cargo test --doc` (the workspace test / CI train); the plants run them directly.

Also changed: the localedef crate's tests read compiled category files by item number through a support module,
`crates/locale/tests/items/mod.rs` (`prog.rs` and `reference.rs` include it; test code, not library API: fourth
session).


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

Fourth session (LANGINFO-TYPED-KEY-3, review CR-LANGINFO-TYPED-KEY-2-R1): (1) blocking: niji-locale's public
`items::Items` moved to `crates/locale/tests/items/mod.rs`. niji-locale's crate doc has two `compile_fail` examples
written from a dependent's position (`use niji_locale::items::Items`, E0432; `Category::item`, E0624) and one
positive example. D-7.26 names `Key::nl_item` and its guard. (2) strftime_c +2.0: the cause was
`langinfo_in`'s run-time category check. The `LC_TIME` keys are now `key::TimeKey(usize)` (category in the type,
made only in key.rs, `From<TimeKey> for Key`), and `langinfo_in` / `langinfo_string_in` take a `TimeKey` and read
`Cat::Time` with no check. Another category's key does not compile there (compile_fail E0308; E0423 for making a
TimeKey outside). `Key::is_in` is gone, and so is plant `in-category-unguarded`. Test
`one_category_reads_take_only_their_keys` became `time_keys_read_their_items` (every named LC_TIME key against
its keyed read, plus two ABI `nl_item` anchors). lctime re-exports the key names unchanged (review note 4:
`AM_STR`, `PM_STR`, `ERA_NUM_ENTRIES`, `TIME_CODESET`). Plants: `handoff/LANGINFO-TYPED-KEY-3-plants.txt`, 5/5
caught. The inherited three (item-public, file-item-public, key-field-public) cover code this leg did not change.
Jobs proving 0b495a6bb (later commits: handoff and report only): `langinfo-typed-key-3-gate`, `-plants`, `-counts`, `-precheck`.

Counts (job `langinfo-typed-key-3-counts`, shiki role sh4): release products staged with `cargo xtask bench --stage
--only cbench_time,cbench_locale`. The head is 0b495a6bb; the merge-base tree 6aa4a10f6 is LANGINFO-TYPED-KEY-2's staged
`base`. Method: perf stat instructions:u with ASLR off, 3 runs per row; (total minus the empty-row run, 46150) / 7M calls.

| row | base 6aa4a10f6 | head | change |
|---|---|---|---|
| strftime_c | 1073.0 | 1073.0 | 0 (was +2.0) |
| strptime_iso | 1275.0 | 1260.0 | -15.0 (-1.2%) |
| strftime_iso | 742.0 | 742.0 | 0 |

Spread of the same binary across its 3 runs: at most 35 (strftime_c) and 133 (strptime_iso) instructions per
whole run of about 7.5e9, i.e. under 0.00002 per call. The +2.0 was real, and the typed key removed it.

Review notes not done (not blocking; scope was blocking items only): note 1 (memo-sites `nl_item(` backstop), note
3 (`langinfo` returns `Bytes(&[])` for a key with no category but `Bytes(b"\0")` for an unknown index), and note 5
(no compile_fail yet for `TimeNames::item(i)` / `Answers::get(number, index)`).

Fifth session (LANGINFO-TYPED-KEY-4, branch `task/langinfo-typed-key-4`): no code change. The last red
(handback-check static on 0b495a6bb) was xtask failing to link in the shared handback-check tree (undefined hidden
symbols from a corrupted incremental cache; cleared by the coordinator), not this branch. On this head, synced to
shiki role sh3: `cargo xtask static` rc 0, `cargo xtask clippy` rc 0 (foreground, logs in shiki
~/work/LANGINFO-TYPED-KEY-4/). The four jobs of the last leg ended rc 0 and ran on 0b495a6bb, the same code tree
as this head (the commits after it touch only handoff/). Precheck in role sh3 still judged them stale: they ran
in role sh4, and sh3 judges by its own sync's file times (49 files another story's tree had left different). So the
gate and plants were rerun on 3f2670b9c in sh3 (sync base origin/next; `.changed` is the whole chain against
merge base 6aa4a10f6): `langinfo-typed-key-4-gate` rc 0 (`affected: ok`), `langinfo-typed-key-4-plants`
(handoff/LANGINFO-TYPED-KEY-3-plants.txt) 5/5 caught. Counts stay `langinfo-typed-key-3-counts` (0b495a6bb, same
code). Superseded: `langinfo-typed-key-4-precheck` (red only for the stale-job judgement above).
origin/next is 114 commits past the merge base, with code in files this chain changes (crates/boundary/src/locale.rs,
bench/waste/memo-sites.tsv); the train's merge with next decides those.

## Next step

1. Land if the gate and plants are green.
2. Optional follow-ups: review notes 1, 3 and 5 above (each small).
