---
section: changes
---
- **`iconv` converts ISO-2022-JP, UTF-7 and UTF-7-IMAP:** `iconv_open` and the `iconv` utility now accept
  `ISO-2022-JP` (also `CSISO2022JP`, `ISO2022JP`; Japanese mail and manual pages), `UTF-7` (also `UTF7`) and
  `UTF-7-IMAP` (IMAP mailbox names), in both directions, and `iconv -l` lists them. They carry their shift state
  across calls and write the return to the initial state when flushed, and they match the reference conversion on
  8,820 probed cases (invalid input, sequences split across calls, small output buffers, `//IGNORE`,
  `//TRANSLIT`); the one deliberate difference keeps transliterated ISO-2022-JP output well-formed when the output
  buffer fills after an escape (`docs/differences-from-glibc.md`). The rest of the ISO-2022 family and the stateful
  EBCDIC sets are still unsupported.
