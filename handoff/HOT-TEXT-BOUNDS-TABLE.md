# HOT-TEXT-BOUNDS-TABLE: the start-up bounds as one keyed, line-stable table

Branch `task/hot-text-bounds-table`; code head 8f59a9e7c (gate), plants file head 3202a2643 (plants), this note on top.

## What changed
- The 15 bound constants of `crates/core/tests/hot_text_products.rs` are the 19 rows of
  `crates/core/tests/data/hot_text_bounds.tsv` (`DYN_RATIO` became `DYN_RATIO/<mode>`, `DYN_START_RATIO` and its
  `_OTHER` became `DYN_START_RATIO/<model>` and `DYN_START_RATIO/*`). Read through `include_str!`; columns key, value
  (`N` or `fast/release`), what. Each row's old doc comment moved with it into the `#` block above the row.
- Layout rule, enforced by `parse_bounds`: rows sorted by key (byte order, each once), a `#` line right above every
  row, an empty line right below. So no two rows ever touch. Tighten a row by changing its value and adding one line
  at the end of its block.
- New tests: `harness_bounds_parser_refuses_touching_unsorted_and_malformed_rows` (the parser) and
  `harness_bounds_table_holds_exactly_the_bounds_the_tests_read` (every key read exists with its shape; no orphan).
- No merge driver or keyed-table tool existed (bench/*.tsv are plain line tables, no .gitattributes driver); plain
  git merges are enough with this layout.

## Proof
- Same values: the conversion script asserted each old constant's value before writing its row; the COUNT lines print
  the same bounds (e.g. `ratio 345/1000 (bound 345/1000)`, `bounds 24, 5`).
- Merge: a scratch repo, two branches each tightening a different row, merged with `git merge`. Clean for:
  neighbouring rows (DYN_RATIO/tool + /true), the same with a history line added to each block, two CPU-model rows,
  and two rows far apart. Control: the old neighbouring constants conflict.
- Gate `hot-text-bounds-table-gate-2` (shiki, 8f59a9e7c): green. `cargo xtask affected` maps the .tsv to
  hot_text_products ("the test names the file").
- Plants `hot-text-bounds-table-plants-3` (shiki): one too-tight row per bounded test, read through the table
  (enforced for the ratio rows), plus the parser's checks.

## Not planted, and why (INFORMATIONAL, pre-existing)
On the Haswell-EP host (fast products) at the base, four ratios already read over their bounds: setlocale + printf
1129 > 1103, dynamic true 1375 > 1355, locale 1682 > 1410, tool 1697 > 1440. These are non-blocking FAULT-COUNT
reports (D-X.136), and the values are unchanged here. The enforced baselines of those two tests fail, so TRUE_RATIO,
LOCALE_RATIO and DYN_RATIO rows have no plant on this host.

## Next
None for this story. Optional: a D-X row recording the table layout rule (local detail; not reserved here).
