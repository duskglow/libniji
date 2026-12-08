# ICONV-ISO2022JP-UTF7: handoff after leg 2 (converters written, probe-diff at zero)

**State.** Branch `task/iconv-iso2022jp-utf7`, role mei `~/w/s1`. Leg 1 probed stock and fixed the design; leg 2
implemented it: `crates/core/src/iconv/stateful.rs` (ISO-2022-JP, UTF-7, UTF-7-IMAP, their loop, `Conv::flush`,
9 unit tests, all green), the wiring in `iconv/mod.rs` (codecs, tags 22..=24, 6 names, `State.dec`/`enc` packed
into the state word, the translit candidate walk pulled out as `translit()` and shared), the boundary flush
(`IconvArgs::Flush(IconvOut)`, `Conv::flush`) and `csys/util/iconv-names.h`. No jobs run yet (no labels).

**Probe result (mei, `~/work/iconv-iso2022jp-utf7`, kit: `ip.c`, `run_probe.sh CASES TAG`, `cmp.py G N [MAX]`
prints the first differing call per line; local copies in the story's scratch dir).** `cases1` 302 lines,
`cases2` 3,445, `cases3` 1,835 (`gen3.py`: every JIS X 0208 cell by row under //IGNORE, every BMP code point and
an astral stride into ISO-2022-JP//IGNORE, UTF-7, UTF-7-IMAP, 900 seeded random decoder cases with chunking and
small rooms), `cases4` 996 (stock's encoder output decoded back). Differences: 4 lines, all explained:
1. `UTF-8 ISO-2022-JP//TRANSLIT` of U+FF71 (stock `?`, libniji full-width katakana) and U+2460 (stock `(1)`,
   libniji `1`): the existing C-locale derived transliteration (D-6.9); the same gap shows for ASCII and EUC-KR
   targets on next. INFORMATIONAL, not this story.
2. `UCS-4BE UTF-7` of U+D800: the existing UCS-4 decoder rejects surrogates. INFORMATIONAL (leg 1).
3. `UTF-8 ISO-2022-JP//TRANSLIT` room 4, "あ€": libniji writes `ESC ( B` alone, then `EUR` (stock writes `EUR`
   without the escape: malformed). The intended difference, needs its fragment (below).

**Probe-settled corrections to leg 1's notes (now in the code):** an unassigned JIS X 0208 pair under //IGNORE
skips ONE byte; a stateful source reports target-side failures (E2BIG, EILSEQ for a character the target lacks)
at the MARK, with the state there (ISO-2022-JP too: an escape does not move the mark); an //IGNORE skip does not
move the mark; an incomplete end after an //IGNORE skip is still EINVAL for a stateful source; a translit
candidate's first escape may be written alone on E2BIG (so a 4-byte buffer progresses).

## Exact next steps
1. Commit the probe kit as proof: `ip.c` -> `tools/probe/iconv_steps.c` (with a header comment on the line
   format), the case generators/lists as the proof table: write `spec/encoding/iconv-stateful.md` (stateful.rs's
   docs already point to both paths) summarising the rules and the 4 explained differences with case counts.
2. `docs/differences.d/` fragment (read its README for the table dir) for item 3; no compat flag (reason: the
   reference's output is malformed ISO-2022-JP). `docs/release-notes.d/ICONV-ISO2022JP-UTF7.md`. A D-6.x decision
   row in `plan/07-decisions/` (`ops reserve --story ICONV-ISO2022JP-UTF7 <series>` for the number).
3. Check `crates/core/tests/iconv_cmd_names.rs` passes (names header vs table), spec/encoding/iconv-names.md
   if it lists built-ins; grep codemap for iconv files (`cargo xtask` gen for codemap if stateful.rs needs a row).
4. Plants file `handoff/ICONV-ISO2022JP-UTF7-plants.txt` (docs/plants.md format) on stateful.rs: e.g. Here(1) ->
   Here(2) for unassigned pairs, mark not restored on E2BIG, `-` absorbed always, `+-` decoding, the dash rule in
   the encoder, flush not writing `ESC ( B`, IMAP `,`, the low-surrogate prefix check; each must be caught by
   the unit tests (add tests if one survives).
5. `cargo xtask clippy`, `cargo xtask static`, `cargo xtask precheck`, then the direct gate and plants via
   jobrun (developer-flow.md steps 3-5), `iconv -l | grep -E 'ISO-2022-JP|UTF-7'` on the built utility.
6. Commit (non-WIP subject), report json, handback-check, hand-back with JOBS.
