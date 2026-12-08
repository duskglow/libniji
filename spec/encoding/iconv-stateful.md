# Stateful `iconv` codecs: ISO-2022-JP, UTF-7, UTF-7-IMAP (§6.4)

libniji's three stateful built-in codecs (`crates/core/src/iconv/stateful.rs`), the rules they follow at every edge,
and the black-box proof that they convert as the reference does. Specifications: RFC 1468 (ISO-2022-JP), RFC 2152
(UTF-7), RFC 3501 section 5.1.3 (the IMAP variant of UTF-7). Where the RFCs leave a case open (invalid input, a
buffer that ends inside a sequence, no room, `//IGNORE`, `//TRANSLIT`), the reference library's observed behaviour
decides; nothing here comes from its source.

## Names

`ISO-2022-JP`, `CSISO2022JP` and `ISO2022JP` are one codec; `UTF-7` and `UTF7` another; `UTF-7-IMAP` a third
(the reference lists it as a separate name). All appear in `iconv -l`.

## ISO-2022-JP

* **Decoding.** `ESC ( B` selects ASCII, `ESC ( J` JIS X 0201 Roman, `ESC $ @` and `ESC $ B` JIS X 0208 (one table
  for both: the JIS X 0208 part of EUC-JP). An escape is consumed as a step of its own and writes nothing. An escape
  is read only whole: fewer than three bytes at the end of the input are `EINVAL` (nothing consumed), so a split
  escape completes in the next call. Any other `ESC x y` is the character U+001B (one byte), and the bytes after it
  are read normally. In ASCII bytes below 0x80 stand for themselves; in Roman 0x5C is U+00A5 and 0x7E U+203E. In JIS X
  0208 bytes below 0x21 and 0x7F stand alone; 0x21..0x7E pair with a second byte in 0x21..0x7E (else `EILSEQ`, one
  byte skipped under `//IGNORE`); an unassigned pair is `EILSEQ` and `//IGNORE` skips one byte. A byte from 0x80 up
  is `EILSEQ` in every set.
* **Encoding.** ASCII through `ESC ( B`; U+00A5 and U+203E through `ESC ( J` (Roman stays selected for the bytes the
  two sets share, 0x21..0x7D except 0x5C); everything in JIS X 0208 through `ESC $ B`. JIS X 0212, half-width kana
  and characters outside these sets are `EILSEQ`. When the escape fits but the character does not, the escape
  alone is written (the set has switched) and the call ends with `E2BIG`. The flush writes `ESC ( B` unless ASCII
  is selected; a flush without room is `E2BIG` and keeps the state.

## UTF-7 and UTF-7-IMAP

* **Decoding UTF-7.** Direct bytes: tab, LF, CR, 0x20..0x2A, 0x2C..0x5B, 0x5D..0x7D. `+` needs a following byte (at
  the end of the input: `EINVAL`); `+-` is `+`; otherwise `+` (one byte) starts base64 of UTF-16. Base64 is read one
  byte per step, the bits and a pending high surrogate kept across calls. Any other byte ends base64: a pending high
  surrogate is an error at the mark; six or more pending bits, or nonzero ones, are an error at the terminator;
  otherwise `-` is absorbed, a direct byte is read again in direct mode and any other byte is `EILSEQ`. The end of
  the input checks nothing (the state stays for the next call). The mark is the start of the call, moved after each
  character written and after a high surrogate completes. A low surrogate alone is a character: a target that carries
  surrogate code points (UCS-4, UTF-7) writes it, and one that does not (UTF-8) refuses it at the mark (`//IGNORE`
  drops it and stays in base64). A high surrogate not followed by a low one is an error at the mark. Other errors
  under `//IGNORE` skip one byte at the error (at the mark for the surrogate errors), in direct mode with the bits
  cleared.
* **Encoding UTF-7.** Direct: letters, digits, `'(),-./:?`, space, tab, CR, LF. `+` is `+-` (inside base64 it is
  base64-encoded). Everything else is base64 of UTF-16, whole sextets per character, the leftover bits written at the
  next direct character or the flush (a last sextet, then `-`). A surrogate code point is written as its own
  UTF-16 unit. Leaving base64 writes `-` only when the next
  character is a base64 letter or `-`. Each character is written whole or not at all (`E2BIG`). Above U+10FFFF:
  `EILSEQ`.
* **UTF-7-IMAP.** `&` shifts, `,` replaces `/` in base64. Direct: 0x20..0x7E except `&` (`&` is `&-`). In base64 only
  the alphabet and `-` may follow (any other byte is `EILSEQ` there). The encoder always closes base64 with `-`.

## Conversion between two codecs

A descriptor with a stateful side reports a failure of the target (`E2BIG`; `EILSEQ` for a character the target
lacks) at the start of that character, with the source's state as it was there: an ISO-2022-JP escape and a UTF-7 high surrogate do not move it. An
`//IGNORE` skip does not move it either, and an incomplete end of input after a skip is still `EINVAL`. Under
`//TRANSLIT` the first escape of a candidate may be written alone on `E2BIG`, so a four-byte buffer makes progress.

## Proof table

The probe `tools/probe/iconv-steps/steps.c` converts one case per line (`FROM TO CHUNK ROOM HEX`: input fed `CHUNK`
bytes at a time, as a streaming reader does, into `ROOM` bytes of output per call) and prints every call (bytes
consumed, result or errno, output bytes) and the flush. `tools/probe/iconv-steps/run.sh <target/niji> <empty dir>`
builds it against the reference and against libniji, writes the case lists and compares. Run of 2026-12-08 on the
reference system (glibc 2.39), libniji at this change:

| list | generator | what it covers | cases | differ |
| --- | --- | --- | ---: | ---: |
| 1 | `cases_edge.py` | every escape and shift form; a split escape and a split `+x` across calls; unterminated shift at the end; `+-` and `&-`; surrogate pairs whole and split, lone surrogates; //IGNORE, //TRANSLIT; IMAP mailbox names | 302 | 2 |
| 2 | `cases_bytes.py` | every byte alone and after each prefix in each decoder; chunk 1..3 and output rooms 1..5; flush with no room; //TRANSLIT staging | 3,445 | 2 |
| 3 | `cases_sweep.py` | every JIS X 0208 cell under both escapes; every BMP code point and an astral stride into the three encoders; 900 seeded random decoder inputs with chunking and small rooms | 1,835 | 0 |
| 4 | `back.py` | the reference's encoder output of list 3 decoded back, whole and one byte at a time | 1,182 | 0 |
| 5 | `cases_surrogates.py` | lone low and high surrogates, pairs and cut pairs from UTF-7 and UTF-7-IMAP into eleven targets (UCS-4, UTF-32, `WCHAR_T`, UTF-16, UCS-2, UTF-8, ISO-2022-JP, UTF-7, UTF-7-IMAP, ISO-8859-1), whole and one byte at a time, with and without //IGNORE | 1,056 | 168 |

The differing lines:

1. `UTF-8` to `ISO-2022-JP//TRANSLIT` of U+FF71: the reference writes `?`, libniji the full-width katakana; of
   U+2460: the reference writes `(1)`, libniji `1`. Both come from libniji's C-locale transliteration table, shared by
   every target (ASCII and EUC-KR show the same), not from this codec.
2. `UCS-4BE` to `UTF-7` of U+D800: libniji's UCS-4 decoder rejects a surrogate code point (`EILSEQ`) before UTF-7 sees
   it; the reference encodes it.
3. `UTF-8` to `ISO-2022-JP//TRANSLIT`, four bytes of room, "あ€": after the call that ends in JIS X 0208, libniji
   writes `ESC ( B` alone (`E2BIG`), then `EUR`; the reference writes `EUR` with no escape, so its output reads the
   ASCII letters as JIS X 0208. libniji's output is well-formed ISO-2022-JP (`docs/differences.d/iconv/`).
4. List 5, 168 lines: a lone low surrogate from UTF-7 or UTF-7-IMAP into `UCS-4BE`, `UCS-4LE` or `WCHAR_T`. The
   reference writes the surrogate code point; libniji's UCS-4 and `WCHAR_T` encoders refuse surrogates (`EILSEQ` at
   the mark), the same rule as item 2 in the other direction. Into UTF-7 and UTF-7-IMAP the code point is written
   as the reference does.
