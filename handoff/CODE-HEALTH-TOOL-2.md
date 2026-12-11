# CODE-HEALTH-TOOL-2 handoff (continues handoff/CODE-HEALTH-TOOL.md)

Branch `task/code-health-tool-2`, head 8931e4fd8 (stacked on task/code-health-tool f3b625bf6..bb54b2cbf; next
1ff4cfa16). Review CR-CODE-HEALTH-TOOL-R1: the blocking finding is fixed, and all 7 notes are handled (below).
handoff/CODE-HEALTH-TOOL.md still holds the earlier decisions; this note replaces its numbers and its agreement table.

## What changed

- Blocking 1: a test range opens only when an item starts after the attributes: an item keyword (`fn`, `mod`, `impl`,
  `struct`, ..., `let`), a block, or a macro call `name!`, after an optional `pub(..)`. A `#[cfg(test)]` on a field,
  struct-literal field, variant, arm or expression marks nothing. locale/classes.rs `struct Pool` and
  `ClassTable::mode` are measured again. Fixture `cfg_test_on_a_field_marks_no_item`, plant `field-attr`.
- Note 3: test attributes are parsed (`scan::test_attr`): `#[test]`, or `#[cfg(p)]` where p is `test` or an `all(..)`
  with such an argument. This is used for items, declared `mod x;` and `#![..]` file attributes. `not(test)` and
  `any(test, ..)` stay library code. A C head starting `const`/`struct x *` is a function (data has `=` or does not
  end in `)`).
- Note 2: test lines are a per-line `Vec<bool>` built once (`Text::tests`, `FileScan::tests`). in_test and the refs
  scan are O(1) per query. The repeated-line check reuses one buffer. Not changed: `policy::strip` still builds marks
  that audit callers drop (one `Vec<bool>` per file, small next to the stripped `String`).
- Note 7: `--list` takes no other option, and `--check` only `--tsv` (an error, not a silently skipped output).
- Note 1: the module doc states the rules and limits as they stand, with no pointers to files outside the tree.
- Note 4: the health modules wrap at 120 columns (rustfmt `max_width=120,use_small_heuristics=Max`, then hand-wrapped
  strings). xtask long_lines 2 716 -> 2 677. The tool's own files have no line over 120.
- Note 5: plants for both copy windows, the repeated-line skip and declared modules, plus one for each new rule
  (10 in handoff/CODE-HEALTH-TOOL-2-plants.txt). The renamed fixture used to share 13 lines, so 12 vs 13 went unseen.
  It now pins 12 on both sides.
- Note 6 (traced): measure.py abstracts numbers to `N` and then its identifier pass turns `N` into `I`, so a
  literal and a named constant are one token. ld/elf.rs `check_verdefs`/`check_verneeds` are the same 13-line walk
  except `first_chunk::<VERDEF_SIZE>` vs `<16>`: a real renamed copy. The tool now abstracts numbers like names.

## Agreement with measure.py per area (both run on mei on 1ff4cfa16 + this branch; scratch compare script)

208 of 253 area x signal cells are equal. Renamed copies are equal in every area (library 1 543). Exact copies,
long/branchy/deep counts and memo statics are equal or differ only where the rules differ. The remaining differences
come from 4 rules:
- functions found (+4 to +55 per area: char literals and `[T; N]` signatures no longer hide or merge bodies);
- code and long lines in inline test code are excluded (core long lines 839 vs 557, math 238 vs 97, xtask 4 114 vs 2 677);
- scope is `crates/*/src`: the prototype also counts `crates/libc-so/placeholders` (318 vs 9 code lines); spectest 74 vs
  49 code lines is not traced;
- csys is new (351 code lines, 27 functions); math allows 179 vs 200 (multi-line attributes parsed).

## Library totals on this head (next 1ff4cfa16)

Code lines 153 566, functions 14 003, long/branchy/deep 44 / 101 / 50, renamed 1 543, exact 579, long lines 3 020,
huge files 3, allows 1 679 (55 without a reason), tier fns 319, memo statics 22.

## Not redone, open

- Cost: not re-measured on this head (no counts job). The changes remove per-line range scans (cost can only fall);
  the last measured ratio is 0.85x unsafe-audit (code-health-tool-counts2, f3b625bf6).
- Plans doc and measure.py are still only on task/code-health-baseline (flag #10513).
- Next step: CODE-HEALTH-RATCHET (precheck/static clause on `--base` deltas per crate and per function).
