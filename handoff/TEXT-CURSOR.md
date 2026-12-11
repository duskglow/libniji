# TEXT-CURSOR handoff (after leg 2 of run 1)

Branch `task/text-cursor`, code head `9c9a4911d` (base next 7a52806b3). Role shiki:~/w/sh5.

## Decisions in force (D-4.74)

- **One cursor trait, `niji::text::Source`** (crates/core/src/text/source.rs, re-exported from `niji::text`): scanf's
  `num::parse::Cursor` moved and widened, as the coordinator's 12-10 23:50Z note asked. `peek`/`bump`, `taken()`,
  bulk hooks with defaults `window()` (none: engines go unit by unit), `take(n)`, `digits(base)` (window-aware).
  `Held: Source` = text in memory (`known`, `more`, `rest`) for the floating head parse and collation by rules.
  `Known` = the explicit slice adapter. `bytes::Unit::{as_code, of_code}`. scanf's sources (Reader, Copied, InPlace,
  Limited) implement Source (`taken` = `used()`; no window yet, so scanf behaves as before).
- **`strz::ZText`** (boundary) implements Source + Held; `bump` = `take(1)`, `take` clamped to scanner-reported units.
- **Integer engine = the prototype's** `strto_int` (white space, then `read_integer`), `strto_i64`/`strto_u64`;
  `parse_i64`/`parse_u64` generic over Source; `0b` only when `bin` (C23 strtol, scanf `%b`). Leg 1's look-ahead
  `prefix`/`digits` are gone. Narrow strtol keeps `parse_i64_short` (STRTOL_HEAD) until PERF-NUM-PARSE-CURSOR.
- **One lint**: leg 1's `text-reads` (xtask/src/textreads.rs, docs/text-reads.tsv) is withdrawn; PRECHECK-WASTE-CHECKS'
  `measure-sites` (handed back, not landed) is the allow-list. Flag #10490 (info) says so.
- Kept from leg 1: `niji_machine_wcsnlen` (scan.S SSE2/AVX2), `strz::wide_len`, the engines, the adopters, the tests,
  the four cbench_opt rows.

## Jobs (shiki)

- Leg 2: `text-cursor-l2-clippy2` (workspace clippy, clean), `text-cursor-l2-gate1` (direct gate on 9c9a4911d),
  `text-cursor-l2-plants1` (handoff/TEXT-CURSOR-plants.txt, 8 plants), `text-cursor-l2-counts2` (script
  ~/work/TEXT-CURSOR/counts.sh: merge base vs head built in RAM; tailcost harness T = 0/200/4000; bench --compare
  --counters cbench_opt, cbench_locale, cbench_memref, cbench_startup). Results: see the hand-back / report.
- Superseded: leg 1's `text-cursor-gate2` (stopped by me at 00:47Z after `test -p niji`, `-p niji-boundary` (native,
  interposed, products), charmaps, legacy, locale, math all ok: superseded by the re-aligned code);
  `text-cursor-l2-clippy1` (two errors, fixed), `text-cursor-l2-quick1` (cancelled while queued),
  `text-cursor-l2-counts1` (refused: script not installed).

## Open questions / rulings

- RULING NEEDED (flag #10467, from leg 1): D-4.14 says OD-C2 did not cover wide text; the brief ordered the wide
  scanner. Recommend: amend D-4.14 by D-4.74 (wide text read by aligned vectors under the byte scanners' contract).
- Not done: `strz::whole(p, Whole::<reason>)`. Recommend doing it inside PRECHECK-WASTE-CHECKS' `measure-sites` once it
  lands (the lint reads the `Whole::` value; baseline `strz()` rows stay `legacy`), not as a 464-site mass rename.
- Valgrind: the wide scanner reads whole aligned vectors past the terminator (as the byte scanners do). INFORMATIONAL.

## Adoption guide (for PERF-NUM-PARSE-CURSOR, PERF-SPAN-CURSOR, PRINTF-LITERAL-SPAN, STRPTIME-SETUP-ONCE)

1. At the export, replace `strz::strz(p)` with `strz::byte_text(p)` (wide: `strz::wide_text(p)`): NULL is `EFAULT`
   from the constructor, nothing is read first.
2. Give the engine the source (`&mut impl niji::text::Source`): searches, spans and compares use `niji::text::{find,
   find_or_end, find_where, span, compare}`; integers use `num::parse::strto_int` (or `parse_i64`/`parse_u64`); an
   end pointer is `taken()` (or the engine's `used`), never `s.len()`.
3. A grammar that needs look-ahead peeks one unit and takes a unit only once it continues the text (read_integer's
   `bare_prefix` shows how to answer "0x" without looking two ahead). Floating text needs `Held` (`parse_float_text`).
4. Needing the whole text (a copy, the length as the answer, a set, a key) is `Held::rest()` inside the engine or a
   whole read with its reason row in measure-sites.tsv. A slice already in hand goes in through `Known::new`.
5. Delete the site's measure-sites.tsv row; prove with a page-end test (text on a page's last units before PROT_NONE,
   machine_scanners `wide_functions_never_read_past_the_page_holding_the_terminator` is the pattern), a window-split
   test (text::source's `Drip`, with and without a window), a T = 0/200/4000 tail row (tailcost / cbench_opt), and
   plants on the engine and the adopter.

## Exact next step

Read the three jobs' results (hand-back lists them). If all green: nothing left of the primitive and wide adopters;
next leg = `Whole::<reason>` in measure-sites after PRECHECK-WASTE-CHECKS lands (merge of next needs the
coordinator's word), and drop the stale measure-sites rows.
