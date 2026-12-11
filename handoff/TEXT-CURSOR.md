# TEXT-CURSOR handoff (leg 1 of the story; next leg: re-align the interface, then prove)

Branch `task/text-cursor`, head `14948280c` (from next 7a52806b3). Role shiki:~/w/sh5. Leg 1 jobs on shiki:
`text-cursor-clippy4` (clippy clean), `text-cursor-check7` (`cargo xtask static` clean, incl. the new `text-reads`),
`text-cursor-gate1` (SUPERSEDED: traceability, a wrong clause id, fixed in 3136f5f65), `text-cursor-gate2` (direct
gate on 3136f5f65, FULL-escalated for xtask ("FULL: the train's", xtask/src changed), still running at 00:35Z: so far
`test -p niji` ok, `test -p niji-boundary (native)` ok (the new wide tests included), one FAIL: `xtask tests that
run no products` = affected::tests::audit_modules_are_leaves, fixed in 14948280c). The role stays BUSY until gate2
ends (sync rc 4): wait for it (`~/bin/jobwait text-cursor-gate2`), read the rest of its log, then sync and gate again.

## COORDINATOR NOTE (2026-12-10 23:50Z, verbatim; it wins over the brief)

"EFFICIENT-BY-CONSTRUCTION s design analysis (docs/plans/EFFICIENT-BY-CONSTRUCTION-DESIGN-ANALYSIS.md on
task/efficient-by-construction, section 3, and its prototype proto/p1-cursor-engine.patch) reviewed your interface.
Align with it: one cursor trait, niji::text::Source (today num::parse::Cursor, moved and widened), shared with scanf;
bulk hooks the source may implement (digits, span(set), window() for FILE buffers); a taken()/used count so the
length comes from the same pass; strz() renamed strz::whole(p, Whole::<reason>) so the reason is a value at the call
site as well as an allow-list row; one waste lint and one allow-list (extend PRECHECK-WASTE-CHECKS). Its prototype
already moved three integer grammars onto one engine with 2035 edge inputs matching: reuse it, do not redo it."

Conflict with leg 1 (say so in the hand-back): leg 1 made a second trait, `niji::cursor::Text` (crates/core/src/cursor.rs:
`known()`, `more()`, `take(n)`, `pos()`, provided `window()`, `at(i)`, `rest()`), beside `num::parse::Cursor`
(peek/bump/digits, scanf's). The lint keys reasons only in `docs/text-reads.tsv`, not at the call site.
PRECHECK-WASTE-CHECKS has not landed (no lint of its own exists): `text-reads` is the one waste lint; it extends.

## Done in leg 1 (keep; re-point, do not redo)

- **Scanner** `niji_machine_wcsnlen(s, max)` (csys/src/machine/scan.S, end of file; header, `ffi.rs`, portable
  stand-in in `strz::portable`): SSE2 + AVX2; the aligned 64-byte group holding `s` read whole with fixed work (the
  first window costs the same at any tail: the 5-instruction bar), then 64-byte groups while one starts before
  `s + 4 max`; `max >= 2^45` = no bound; contract: `s` 4-byte aligned, `max >= 1`. AVX2 loop 9 instr / 16 units.
  `strz::wide_len` (D-4.21 settle, cold `rescan_wide`, unaligned pointers unit by unit) under `wcsz`, `wcsz_n`,
  `wcsz_mut`, so wcslen/wcsnlen/wcscpy/wcsdup/... are vectorised.
- **Boundary cursor** `strz::ZText<'a, T: Scanned>` from `strz::byte_text(p)` / `strz::wide_text(p)`: `seen` = units
  reported non-terminator from the start; first fetch to the end of the start's 64-byte group, later fetches
  `next_power_of_two(known bytes)` clamped 64..4096; `rest()` = one unbounded scan. `Scanned` (u8 -> strnlen,
  i32 -> wcsnlen) also feeds `find_rest` (strstr/wcsstr fallback).
- **Engines** (core/src/cursor.rs): `find`, `find_or_end`, `find_where`, `span`, `compare(a, b, End::{Zero,First},
  fold)`. `End::Zero` = strcmp/wcscmp/wcscasecmp rule (the end is a zero unit, negative wchar_t below it);
  `End::First` = the old `a.cmp(b)` slice order that wcscoll used by code point (a proper prefix first). Keep both.
  `locale::compare_wide` takes cursors (code point: streaming; rules: `rest()` both). `parse_i64`/`parse_u64` take the
  cursor (`prefix`/`digits` via `byte_of(t, i)` look-ahead); `parse_float_text` = `parse_float_head` on the known
  units, reading on while it says None; `parse_float_head` now also returns "no number" once
  `lead spaces + 8 + radix.len()` units are known (so "xyz..." is not read to its end).
- **Adopters**: s04 wcscmp, wcscoll, wcscoll_l, __wcscoll_l, wcscasecmp(_l), wcschr, wcschrnul, wcsspn, wcscspn,
  wcspbrk; s08 all `wcsto*` (46 sites, group == 0); string_compat `strtok`/`strsep` over `TextAt` (now a GAT cursor +
  `cut(addr)`), so strtok, strtok_r, wcstok, strsep read only to the token end. Narrow s08 callers and the grouped
  paths carry `Known::new(...)` explicitly (PERF-NUM-PARSE-CURSOR moves them).
- **Lint** `cargo xtask text-reads [--list]` (xtask/src/textreads.rs, in `static_list`): reader calls (strz, strz_opt,
  strz_n, strz_mut, strz_mut_z, strz_mut_or_empty, wcsz, wcsz_n, wcsz_mut, strz::len) per (file, fn, reader) must
  match `docs/text-reads.tsv` (count + reason); new, changed and stale rows fail. Seeded 415 rows by
  /home/claude/w/.scratch/TEXT-CURSOR/gen_tsv.py from `--list`: 41 reasoned (the wide whole-reads), 87
  `INSTANCE: <brief>`, 287 `SEED: ... not reviewed yet`.
- **Tests**: cursor.rs unit tests (a `Drip` cursor revealing k units per read: engines = slice answers at every
  split, reads stop at the answer, integer/float parse = whole-text answers at every split); machine_scanners.rs
  `wide_scanner_finds_the_first_zero_unit_at_every_alignment_and_length`,
  `wide_functions_never_read_past_the_page_holding_the_terminator` (every adopter on the last unit of a page before
  PROT_NONE, both levels), `wide_compares_keep_their_end_rules`. Not yet run (gate1 runs them).
- **Bench**: cbench_opt `wcstol_tail200`, `wcscmp_diff0_4000`, `wcschr_tail4000`, `wcslen_4000` (+ budgets.tsv).

## Exact next step

1. Read gate1's log; fix what it names. 2. Read the design analysis section 3 and `proto/p1-cursor-engine.patch`
(task/efficient-by-construction). 3. Re-align: move `num::parse::Cursor` to `niji::text::Source` (crates/core/src/
text.rs), widen it with `taken()` and the optional bulk hooks (`window()` = leg 1's known slice; `span(set)`,
`digits`); implement it for `ZText` and `Known` (and scanf's sources); make leg 1's engines generic over `Source`
(window hook when present, peek/bump otherwise); take the prototype's integer engine (`read_integer` for the strtol
family, its 2035 edge inputs) instead of leg 1's `prefix`/`digits` rewrite; rename `strz()` -> `strz::whole(p,
Whole::<reason>)` and make `text-reads` read the `Whole::` value (one allow-list). 4. D-4.74 row (reserved; not
written), `docs/release-notes.d/TEXT-CURSOR.md`, plants file `handoff/TEXT-CURSOR-plants.txt` (7: wcsnlen AVX2 head
`shrq %cl` dropped; wcsnlen SSE2 found path `subq %rdi` dropped; cursor `find` returns `i` not `pos + i`; ZText
`n < limit` -> `<=`; wcscmp `End::Zero` -> `End::First`; strtok without `take(start - pos)`; text-reads `calls` never
matching). 5. Gate, plants, counts (`cargo xtask bench --compare --counters`, rows above + every bench row, ASLR off,
loader proved), then the hand-back with JOBS.

## Open questions / rulings

- RULING NEEDED (flag #10467, info): D-4.14 says OD-C2 did not cover wide text; the brief ordered the wide scanner
  (`niji_machine_wcspair` already reads wide text in vectors).
- Valgrind: the wide scanner reads whole vectors past the terminator inside its aligned group (as the byte scanners
  do); memcheck may report them for internal callers (no `__GI_` redirect name for wcsnlen). INFORMATIONAL.
- `__wcsto*_internal` with group != 0 keeps a whole read (grouping parser takes a slice; row in text-reads.tsv).

## Adoption guide (draft, for PERF-NUM-PARSE-CURSOR, PERF-SPAN-CURSOR, PRINTF-LITERAL-SPAN, STRPTIME-SETUP-ONCE)

1. At the export, replace `strz::strz(p)` with the cursor (`strz::byte_text(p)`, wide `strz::wide_text(p)`); NULL is
   still `EFAULT` from the constructor, read nothing first. 2. Give the engine the cursor: search/span/compare use the
   leg-1 engines; a parser indexes with look-ahead (`at(i)`), never `s.len()`; an end pointer is `pos()`/`taken()`.
3. Needing the whole text (copy, set, collation weights) is `rest()` inside the engine, or a whole read with its
   reason. 4. Delete or re-reason the `docs/text-reads.tsv` row (`cargo xtask text-reads --list` prints the rows).
5. Prove: a page-end test (string on a page's last units before PROT_NONE), a window-split test (Drip), a tail row in
   cbench_opt (T = 4000 minus T = 0 <= 5 instructions), and plants on the engine and the adopter.
