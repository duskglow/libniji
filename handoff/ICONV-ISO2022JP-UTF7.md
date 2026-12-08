# ICONV-ISO2022JP-UTF7: handoff after leg 1 (probing done, design fixed, code started)

**State.** Branch `task/iconv-iso2022jp-utf7` (from origin/next 3c03c210b), role mei `~/w/s1`. Leg 1 checked the
premise (TRUE: on next, libniji's `iconv_open` returns EINVAL for ISO-2022-JP, CSISO2022JP, ISO2022JP, UTF-7, UTF7,
UTF-7-IMAP: 302/302 probe cases NOOPEN), probed stock 2.39 in about 3,700 cases and fixed the design below. Code so
far: `jis.rs` gained `jis0208_at` / `jis0208_of` (not used yet: WIP). No jobs to name yet.

**Probe kit (do not redo).** In the story's scratch directory: `ip.c` (per-call black-box probe: `FROM TO CHUNK
OUTROOM HEX [FLUSHROOM]` per stdin line; prints consumed/result/output per call, then the flush), `gen1.py`,
`gen2.py` (case generators), `run_probe.sh CASES TAG` (builds ip.c against stock and against the role's libniji
static libc.a, writes g-TAG/n-TAG, prints the differing line count), `g-1.txt` `g-2.txt` (stock results),
`notes.md` (the rules below, short form). On mei the same kit is in the work dir `iconv-iso2022jp-utf7`.
Next leg: commit `ip.c` as `tools/probe/iconv_steps.c` and the case lists as the proof table; run
`run_probe.sh` until `differ 0` (except the difference named below).

## Probe-settled behaviour (stock)

ISO-2022-JP decode: ESC needs 3 bytes (fewer: EINVAL, nothing consumed). `ESC ( B`, `ESC ( J`, `ESC $ @`, `ESC $ B`
switch set and are consumed as their own step (no character: chunked input returns 3 with no output). Any other
`ESC x y` (also `ESC $ ( D`, `ESC ( I`, `ESC $ A`): ESC is U+001B, one byte, the rest read normally. ASCII mode:
bytes below 0x80, else EILSEQ (skip 1). JIS-Roman: 0x5C is U+00A5, 0x7E U+203E. JIS X 0208 mode: bytes below 0x21
and 0x7F are single characters; 0x21..=0x7E start a pair whose second byte must be 0x21..=0x7E (else EILSEQ,
`//IGNORE` skips 1, as EUC-JP); an unassigned pair skips 2; 0x80 and above EILSEQ skip 1. Table: EUC-JP's JIS X
0208 variant (`jis.rs`), the same for `$@` and `$B`.

ISO-2022-JP encode: ASCII through `ESC ( B`; U+00A5, U+203E through `ESC ( J`; JIS-Roman mode keeps 0x21..=0x7D
except 0x5C (controls, space, `\`, `~`, DEL switch back to ASCII); JIS X 0208 through `ESC $ B` (never `$@`). No JIS
X 0212, no half-width kana, tag characters U+E0000.. are EILSEQ (unlike EUC-JP). U+001B and SO/SI pass as bytes.
E2BIG: when the escape fits but the character does not, the escape is written alone and the set switched (`[0 E2BIG
1B2442]`), then E2BIG. Flush writes `ESC ( B` unless in ASCII; flush E2BIG writes nothing and keeps the state.
`//TRANSLIT` candidates are staged (escape + candidate atomic), e.g. "あ€" -> `ESC $ B $" ESC ( B EUR`, count 1.

UTF-7 decode: direct bytes 09 0A 0D 20-2A 2C-5B 5D-7D (not `\`, `~`, controls, 0x80+). `+` needs a next byte
(else EINVAL, 0 consumed); `+-` is `+`; otherwise `+` (1 byte) enters base64. Base64 chars accumulate (one byte
per step, state kept across calls); every 16 bits is a unit. Any other byte ends base64: a pending high surrogate
is an error at MARK; pending bits >= 6 or nonzero are an error at that byte; else `-` is absorbed and a direct
byte is read again (an invalid one: EILSEQ at it). End of input checks nothing (pending bits dropped, flush writes
nothing). MARK = the call's start, moved after every character written and after a high surrogate completes.
Lone low surrogate: EILSEQ at MARK (`+3gE-` -> 0; `a+3gE-` -> 1); `//IGNORE` drops the unit and stays in base64.
Every other error under `//IGNORE`: skip 1 byte at the error position (MARK for surrogate errors), direct mode,
bits cleared (`+2D3YPd4B-` -> outputs `Pd4B-`; `+2D0AYQ` -> `YQ`). Without IGNORE the state returned is the
state at the reported position.

UTF-7 encode: direct = A-Z a-z 0-9 `'(),-./:?` space TAB CR LF; `+` -> `+-` (inside base64 it is base64-encoded);
the rest (incl. the optional-direct set, `\`, `~`, controls, DEL) base64, UTF-16 units, whole sextets written
per character, leftover bits kept; per character atomic for E2BIG. Leaving base64 before a direct char: the
leftover sextet, then `-` only if that char is a base64 char or `-`. Flush: leftover sextet + `-`; flush E2BIG
keeps the state. Code points above U+10FFFF: EILSEQ.

UTF-7-IMAP (RFC 3501 5.1.3): `&` shift, `,` for `/`. Decode: direct 0x20..=0x7E except `&`; `&-` is `&`; inside
base64 only base64 chars and `-` (anything else EILSEQ at it, IGNORE: skip 1, direct). Encode: direct 0x20..=0x7E
except `&` (`&-`); `-` always closes base64; `&` while in base64: close, then `&-`.

## Design (decided; follow it)

* `Codec::Iso2022Jp`, `Codec::Utf7`, `Codec::Utf7Imap`; tags 22..=24 in `tag`/`untag`; NAMES +6
  (`csys/util/iconv-names.h` too; `BY_LEN` is u128 so <= 128 names: 114 fine). `decode`/`encode` arms for them
  are never reached (return `Invalid(1)` / `None`).
* `State` gains `dec: u32` and `enc: u32`, packed into the state word above bit 2 (`dec` bits 8..40, `enc` 40..56).
  ISO-2022-JP: 0 ASCII, 1 Roman, 2 JIS X 0208. UTF-7 dec: bit0 base64, bits1-4 bit count (< 16), bits5-19
  bits, bit20 high pending, bits21-30 high surrogate low 10 bits. UTF-7 enc: bit0 base64, bits1-2 count/2,
  bits3-6 bits.
* New `crates/core/src/iconv/stateful.rs`: its own loop, entered at the top of `convert_with` when either codec is
  stateful (one discriminant test on the hot path; leave `impl Conv` order alone: the hot-text list keys
  mangled names). Pure decode step `(dec, rest) -> Char(c, n, dec') | Shift(n, dec', moves_mark) | Incomplete |
  Here{skip, to_direct} | AtMark | LowAlone(dec')`; other sources go through `Codec::decode`. Encode step stages
  `(escape_len, total, enc')` in a 16-byte buffer: write all, or the escape alone (ISO-2022-JP), or E2BIG.
  Translit for a stateful target: candidates staged atomically with a tentative state; extract the candidate
  walk of `encode_char` into a generic helper shared by both (no memo on the stateful path).
* `Conv::flush(&mut self, out) -> Outcome`; boundary `IconvArgs::Flush` carries the `IconvOut`
  (`crates/boundary/src/conv.rs` `iconv_args`, `crates/boundary/src/iconv.rs` `convert`).
* Difference (fragment in `docs/differences.d/`, no compat flag: the reference's output there is malformed):
  after a `//TRANSLIT` E2BIG in JIS X 0208 mode the reference writes the candidate without `ESC ( B`.
* INFORMATIONAL: stock UCS-4 -> UTF-7 accepts a surrogate code point (writes `+2AA-`); libniji's UCS-4 decoder
  rejects surrogates (pre-existing, unchanged).

## Exact next step

Write `stateful.rs` and the wiring above; unit tests in it (cases from `g-1/g-2`: split escape chunk 1-3,
unterminated shift + flush, `+-`, surrogate pairs and errors, IGNORE/TRANSLIT, E2BIG escape-alone); extend
`iconv_cmd_names.rs` expectations if needed; build on mei, `run_probe.sh cases1.txt 1` / `cases2.txt 2` to
`differ 0`; full JIS X 0208 cell + BMP encode sweep against stock; plants file; precheck; direct gate.
