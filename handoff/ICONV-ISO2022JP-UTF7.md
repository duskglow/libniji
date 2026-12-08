# ICONV-ISO2022JP-UTF7: handoff (leg 3, hand-back)

**State.** Branch `task/iconv-iso2022jp-utf7`, role mei `~/w/s1`. ISO-2022-JP (`CSISO2022JP`, `ISO2022JP`), UTF-7
(`UTF7`) and UTF-7-IMAP are built in (`crates/core/src/iconv/stateful.rs`, wiring in `iconv/mod.rs`, the boundary
flush `IconvArgs::Flush(IconvOut)`), listed by `iconv -l` (`csys/util/iconv-names.h`; checked under the built
loader). Decision D-6.22 (amends D-6.8, D-6.9). Differences fragment
`docs/differences.d/iconv/iso-2022-jp-translit-replacement-after-a-full-buffer.md` (no compat flag: the other output
decodes as different text); the old stateful-encodings row now names only the sets still missing. Release note
`docs/release-notes.d/ICONV-ISO2022JP-UTF7.md`. `iconv_products.rs`' recorded differences are gone (empty list);
its oracle also converts into UTF-7-IMAP.

**Proof.** `spec/encoding/iconv-stateful.md` (rules and proof table) and `tools/probe/iconv-steps/` (`run.sh
<target/niji> <empty dir>` builds the step probe both ways, generates lists 1 to 5, compares). 8,820 cases; lists 1
to 4: 4 lines differ (C-locale transliteration x2, UCS-4 decoder refuses U+D800, the ISO-2022-JP translit escape by
design); list 5 (surrogates into eleven targets): 168 lines, all a lone low surrogate into UCS-4/WCHAR_T, whose
existing encoders refuse surrogate code points.

**Leg 3 code changes (probe-settled).** A lone UTF-7 low surrogate is a character (the target decides; `LowAlone`
removed); the UTF-7 encoders write a surrogate code point as its unit; a target-side failure is reported at the
start of the character (`start`), not at the mark a high surrogate moves. Unit tests extended for the five plants
the first run let through (`e2big-not-at-mark`, `leftover-bits-accepted`, `terminator-always-absorbed`,
`plus-inside-base64-as-plus-minus`, `lone-low-surrogate-passes`, the last replaced by plants for the new rule).

**Open (INFORMATIONAL, not this story).** libniji's UCS-4 and WCHAR_T codecs refuse surrogate code points in both
directions where the reference passes them through (169 probe lines). libniji's C-locale transliteration differs for
U+FF71 and U+2460 into every target (D-6.9).

**Jobs.** Superseded: `iconv-iso2022jp-utf7-gate`, `-plants` (before the surrogate fix), `-gate2` (stopped), `-plants2`
(boundary-flush plant survived: the oracle did not compare flushed bytes; fixed). Final: `iconv-iso2022jp-utf7-gate3`, `iconv-iso2022jp-utf7-plants3` (plants file
`handoff/ICONV-ISO2022JP-UTF7-plants.txt`, 18 plants, all CAUGHT), on code head 5670bca5d710.

**Next step if this is not COMPLETE.** Read `~/logs/iconv-iso2022jp-utf7-gate3.log` and `-plants3.log` on mei; fix
what they name; `cargo xtask precheck --jobs <labels> --head <sha>` on s1; handback-check.
