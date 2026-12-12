# STATIC-LINK-PULL: why a static program links all of libniji, and how to link only what it uses

Planning record (Kind: planning). Measured on the Zen 1 build role, release (shipped) products of next a1f8db999,
GNU ld 2.42, gcc 13.3; the static links use `scripts/niji-cc` (`-static -nostdlib`, start object, `libc.a`, `-lgcc`)
on the workload kit's own object files (coreutils 9.12 `printf`, `sort`, `cut`), plus two small programs: `empty`
(`int main(void) { return 0; }`) and `probe` (the libniji#21 shape: `malloc`, `realloc`, `free`, an `open`/`read`
of `/proc/self/status`). The reference column is the host's `libc.a` (glibc 2.39), black-box sizes only.

## 0. Decision rule (stated before the measurements)

A lever is recommended when its effect on the kit's static programs is measured or bounded by a measurement
(a `--gc-sections` link is the upper bound of what any member split can reach), it leaves the generated code of
every function unchanged (no instruction count moves), and it does not raise the start-up page faults of a kit
program. A lever whose gain is only VmSize or file bytes is ranked below one that also removes mapped code.

## 1. What a static link pulls, and why

### 1.1 Sizes (bytes; `size` text = code + read-only data + `.eh_frame`)

| program | libniji default | libniji `--gc-sections` | glibc 2.39 `libc.a` |
|---|---:|---:|---:|
| empty | text 5 283 623, bss 765 032 | text 291 580, bss 140 472 | text 667 565, bss 22 440 |
| probe | text 5 298 267, bss 765 032 | text 344 533, bss 190 344 | text 667 957, bss 22 440 |
| printf | text 5 417 049 | text 2 285 862 | text 774 642 |
| sort | text 5 455 049 | text 2 678 438 | text 1 067 286 |
| cut | text 5 408 025 | text 2 210 502 | text 765 290 |
| file bytes, probe | 20 070 360 | 14 475 128 | 785 360 |

Start-up minor faults (`/usr/bin/time`, three runs): probe 33-35 default, 30-31 gc, 41-43 glibc; printf
(`printf '%d\n' 1`) 61 default, 59 gc, 55 glibc. Faults follow the pages touched, not the image size: the size gap
is VmSize, file bytes and page-cache footprint, worth about 3 faults at start.

### 1.2 Chain 1 (the bulk): all of libniji's Rust code is one archive member

`libc.a` has 367 members: 53 C members (`csys_*.o`, 70 528 bytes text in all), 4 `niji*` members, 309 compiler
builtins, and **one** Rust object, `c-<hash>.<cgu>.rcgu.o`, 5 076 185 bytes text in the release profile (5 692 500
in the `fast` tool profile, where thin LTO also leaves one object). The product crate is a `staticlib` built with
`lto = "fat"`, `codegen-units = 1` (crates/Cargo.toml), so rustc emits the whole library as a single object. The
start object calls the Rust start-up routine, so every static program, even `empty`, references a symbol of that
member and the link editor takes all of it: 5.28 MB of text for a program that calls nothing.

The object already has one section per function and per datum (7 501 `.text.*`, 1 803 `.rodata.*`/`.data.*`
sections) and no `.init_array`, so nothing inside it is a forced root: `--gc-sections` drops 94.5 % of it for
`empty` and `probe`, ending below glibc's static size. The archive member is the unit an ordinary link (no
`--gc-sections`, the default of every compiler driver) can drop, so the granularity, not reachability, is the
whole cause for small programs.

### 1.3 Chain 2: DWARF of the whole library in every static binary

The release products carry line tables (`-Cdebuginfo=line-tables-only`, SYS-DBG-PACKAGE-2, for the debug
package). A static link copies the debug sections of every input object it takes, and `--gc-sections` does not
remove them: `probe.gc` has 13.9 MB of DWARF (`.debug_info` 6.1 MB, `.debug_ranges` 3.0 MB, `.debug_line` 2.6 MB,
`.debug_str` 2.1 MB) around 345 KB of text. The host `libc.a` has no debug sections (2 211 members, none). This is
file bytes only (never mapped), but it is 96 % of a small static program's file.

### 1.4 Chain 3: what stays reachable under `--gc-sections` (programs that use locale, stdio, iconv)

`empty` and `probe` keep about 0.3 MB under gc (heap, unwinder, start-up, configuration, the C locale): no chain
worth a lever there. The coreutils programs keep 2.2-2.7 MB, and most of it is a few tables (kept symbols of
`printf` under gc, bytes):

| kept under gc in `printf` | bytes | area |
|---|---:|---|
| `niji::iconv::cjk_tables::{CODES, CELLS, PAGES}` | 550 596 | iconv CJK codecs |
| `niji::iconv::jis_tables::*` (six tables) | 88 956 | iconv JIS codecs |
| `niji::unicode::tables::{DECOMP, STAGE2, POOL}`, `class_words::LEAVES` | 295 400 | Unicode properties and decomposition |
| `niji::locale::collate::ASCII_POOL` (`.data`) | 84 352 | collation |
| `niji::iconv::aliases::TEXT` | 13 237 | iconv names |
| index tables of the same modules: `cjk_tables::{ROWS, SETS, GB18030_RANGES, SKIP_ROW, SKIP1, FOUR, FOUR_ENC}` 7 937, `unicode::tables::{STAGE1, CCC, RECORDS}` 16 672, `class_words::{C_STAGE1, C_UTF8_STAGE1}` 8 704, `aliases::ROWS` 3 924 | 37 237 | the same areas |
| **all kept tables of these modules** (28 symbols) | **1 069 778** | |
| code: `boundary/src/printf.rs` + `core/src/printf.rs` + `core/src/printf/` | 396 131 | the printf engine |

The table sizes are `nm -S` of the `--gc-sections` link, counted once per address: the split archive also names
each table `__niji_split.<mangled name>` at the same address, so a sum over names counts the split tables twice.
The first five rows sum to 1 032 541 bytes. The 28 table symbols add up to 1 069 778 bytes. The printf engine's
396 KB of code is code volume of one family (section 2), kept because the program uses it.

The roots come from rust-lld `--gc-sections --why-live` on the kit's own link lines, linked against the split
archive (L1) release products. Every kit program measured except `make` and `gzip` keeps the same 28 tables
(1 069 778 bytes): `sort`, `wc`, `md5sum`, `cut`, `tr`, `uniq`, `seq`, `printf`, `ls`, `du`, `sed`, `bash`,
`grep`, `diff` and `tar`. `make` keeps 985 298 bytes: the same set without the three `class_words` tables,
because it has no `iswprint` root. `gzip` keeps 168 832 bytes: `collate::ASCII_POOL` and the three
`class_words` tables, and none of the codec or `unicode::tables` tables, because it reaches no `fopen`, gettext
or `iconv_open`. `gawk` is not counted, because its rust-lld link with `libm.a` fails. The iconv CJK and JIS
tables (about 640 KB) are reached through `Conv::convert`, which dispatches over every built-in codec. Three
places reach it, and each takes the charset **name at run time**:

* `fopen` itself: its `,ccs=CHARSET` arm resolves the name and stores `Conv::convert` as the stream's codec value
  (D-6.21). That arm is inside `fopen`, so every program that calls `fopen` keeps every codec. lld's
  `--why-live` prints one chain per symbol: `setmntent` -> `fopen` in `sort` and `du`, `fopen` in `wc`, and
  gettext (`dcgettext`/`dcngettext`) in the other twelve programs.
* gettext (`intl::converted`): the catalog's header charset and the bound codeset (`bind_textdomain_codeset`)
  are resolved by name over every built-in codec, so a BIG5 or GBK catalog converts. gettext is not a user that
  only converts between the locale's charset and UTF-8.
* `iconv_open`, called by the program: gnulib `unicodeio` (linked into `libcoreutils.a`; live in `printf`), bash's
  `lib/sh/unicode.o` and tar's `utf8.o`.

The Unicode tables have legitimate roots: `class_words::LEAVES` via `iswprint` (gnulib `quotearg`, every kit
program but `make`), `unicode::tables::STAGE2` and `POOL` via the C.UTF-8 classes (`sscanf` -> `wclasses`), and `DECOMP`
via `Conv::convert` -> `derived_translit` (gettext converts with transliteration).

### 1.5 Chain 4: `.bss`

The default link carries 765 KB of `.bss` (glibc: 22 KB); under gc `empty` still has 140 KB: the global locale
slots (`niji_legacy::global_locale::SLOTS`, 114 688) and the C classification table (17 408). Larger arrays reach
programs that use locales: `niji::locale::classes::FILE_TABLES` 278 528, `classes::POOL` 131 336, three 17 408
tables, `niji_boundary::heap::RESERVE_MEM` 65 536. Untouched `.bss` costs VmSize, not faults or file bytes.

## 2. The shared library's own size (code volume; breakdown only, not designed here)

`libc.so.6` (release): text 5 412 265, data 142 600, bss 765 152; host glibc 2.39 `libc.so.6`: 2 085 116, 19 024,
55 080. The whole Rust member, by the source file of each symbol (line tables; inlined code counts toward the
function it was inlined into, so `export.rs`, which holds the exported entry points, absorbs inlined bodies):

| area | bytes |
|---|---:|
| read-only data and tables without line information (iconv CJK/JIS ~640 KB, Unicode ~300 KB, IDNA ~70 KB, collation, charmaps) | 2 019 513 |
| `crates/boundary/src/export.rs` (exported entries with inlined bodies) | 749 502 |
| printf family (`boundary/src/printf.rs` 493 186, `core/src/printf.rs` 276 552, `core/src/printf/` 63 510) | 833 248 |
| Rust `core` library code (formatting, slices, panics) | 261 641 |
| `core/src/pattern` (regex, fnmatch, glob) | 245 047 |
| `core/src/time` | 120 631 |
| `core/src/names` (DNS, IDNA) | 86 483 |
| everything else (stdio, locale, nss, resolver, heap, threads, scanf, argp, ...), each under 60 KB | about 1 400 000 |

Candidates for a later code-volume story, not designed here: the printf family's 833 KB (several times any other
family; likely monomorphised per sink and argument source), the built-in iconv and Unicode tables (data files
loaded by need would shrink both products), and the exported entries' inlined copies.

## 3. Levers

Projected numbers are labelled; every projection is bounded by a measured link above.

### L1 (the pillar): cut the LTO object into section-granular archive members

`cargo xtask so` takes the one Rust object after LTO and writes it back into `libc.a` as many members, one per
allocated section (or per small group of sections that only reach each other), so an ordinary static link pulls
exactly the sections its references reach: the same set `--gc-sections` keeps, without asking the program's build
to pass a flag. The code stays the fat-LTO code (same inlining, same instructions); only the packaging changes.
`libc.so.6` keeps being linked from the unsplit object.

The splitter (in xtask, on the relocatable object; it needs no third-party crate):
1. Members: one per allocated section; `.text.*`, `.rodata.*`, `.data.*`, `.bss.*`, `.tdata.*`, `.tbss.*` and
   `.gcc_except_table.*` keep their names (so the default linker script still groups `.text.startup`,
   `.text.hot`, `.text.unlikely` and the start-up read-only sections exactly as today).
2. References across members: every relocation against a section symbol or a local symbol whose target lands in
   another member is rewritten against a new hidden global `__niji_s<n>` defined at that offset (unique per
   section, so no clash); globals stay as they are (the existing weakening, renaming and `NIJI_LINK_EDGE_*`
   steps of `cargo xtask so` then run per member, unchanged).
3. `.eh_frame`: each FDE moves to the member of the function it covers, with a copy of its CIE; the
   `.eh_frame_hdr` the link editor builds is unchanged in shape. `.note.gnu.property` (SHSTK, D-X.164) and
   `.note.GNU-stack` go to every member.
4. Debug sections are not split (see L2).
5. Checks in the build: linking all members with `--whole-archive` gives the same defined-symbol set and the same
   allocated bytes as linking the unsplit object; each member defines what the archive index says; the static
   conformance suite and the kit run unchanged.

Effect (projected from the measured `--gc-sections` links, 1.1): `empty` 5 283 623 -> about 291 580 text (-94.5 %),
`probe` -> about 344 533, `printf` -> about 2 285 862 (-58 %), `sort` -> about 2 678 438 (-51 %), `cut` -> about
2 210 502 (-59 %). Member-granular pulling equals section reachability when one member is one section; grouping
sections can only keep more. Faults: about -3 at start (measured gc links). Instruction counts: unchanged by
construction (same object code), to be confirmed by the start-up counts.
Cost: one xtask module (an ELF relocatable reader/writer for one object, x86-64 relocations only), about 7 500
members more in `libc.a` (link time of a static program: measure; glibc's archive has 2 211). Risk: layout. Today
the start-up sections of the single member sit together in its order; after the split, the link editor places
pulled members in archive order, so the splitter must write members in the object's own section order (archive
order = today's layout order). Start-up faults of the kit are the bar (developer-flow §9).

**Correction (measured on the implementation, D-X.242).** The premise "the link editor places pulled members in
archive order" is false for GNU ld: it places them in the order it resolves their symbols. Sections whose relative
order the start-up layout needs (the relro cluster, `.data1`, `.rodata1`) were therefore kept as one member each,
which breaks "one member is one section" and with it "member pulling equals section reachability". Measured with
release products (18 kit programs, static, `--version`): text 20 to 60 % below the base's default link (sort
5 471 561 -> 3 318 170), but 1.16 to 2.11 times the base's `--gc-sections` link (sort 2 685 846; gawk 8 729 378 vs
4 141 049), not "about equal". The GNU ld map of an empty `main` (fast-profile products; text 748 934 default vs 311 738 with
`--gc-sections` on the same split `libc.a`) names two pull chains:
- **Start-up cluster members.** The `.rodata1` member (about 130 sections) is taken for one constant and takes
  the closure of every section in it (printf's renderers, getopt, the locale loader); the relro cluster does the
  same. Of the empty `main`'s 541 K of split-member text, 253 K comes first through `.rodata1` and 46 K through
  the relro cluster (55 %); for a printf hello, 252 K of its 2.06 M text.
- **Whole C members.** The C layer's objects (`csys_*.o`) are not split: one reference takes the whole object and
  everything it references (`__printf_chk` takes `csys_9.o` and through it 31 more members).

A third effect shows in start-up faults: the large-bss objects (`.lbss`) a program's start-up touches (the locale
slots and names, the message-catalog state, the secure-mode flag) are in separate members, placed in resolution
order, and no start-up cluster holds them. `--version` page-fault addresses of the static kit (release, the base's
default link against the split one): `.text` faults fall by 1 or 2, but those objects spread from 2 or 3 pages
over 4 to 6, each a read and a write fault (printf 57 -> 59 faults, `.lbss` +5; du +4; gzip and ls +3). The same
cluster placement (by name, without one member) is the fix.

Next step (a story of its own): split the C members with the same splitter, and keep the clusters' order without
merging them into one member; give the start-up `.lbss` objects a cluster of their own. A second consequence of member-granular pulling: a program's **weak** reference to a
libc name resolves only when a strong reference takes that member (as in the reference's static link). The names
that a compiler runtime or a `pthread_cleanup_push` frame references weakly, and that the reference's static link
resolves, are taken by every static link through the link edge `NIJI_LINK_EDGE_WEAK_NAMES` (D-22.16, D-X.242).

Alternatives not taken: no LTO and many codegen units (members per unit, but a unit's closure is large and the
cross-crate inlining every hot path is tuned on is lost: instruction counts would move); `--gc-sections` in the
compiler driver's specs (only for compilers libniji's packaging configures, and it changes what is kept of the
program's own objects, e.g. unreferenced registration sections: a behaviour change for user code).

### L2: no DWARF in `libc.a`'s members

Strip the debug sections from the shipped archive's members (`strip --strip-debug` on each member, as the Debian
helper does for static libraries) and, if the debug package should still cover static programs, ship the unstripped
archive beside it there. Effect (measured, 1.3): about 13.9 MB less per static program file; nothing mapped
changes. Cost: small; first check what `debian/` already does to `libc.a` (the kit links the build tree's archive,
not the package's). Risk: none to code; a debugger stepping into a static program's libc loses line numbers unless
the debug archive is used.

### L3: tables that pull by need (chain 3)

A table of codecs, or a `match` that names every codec, keeps all of them as soon as one is reachable. The rule
(pillar 5, "pay for what you use"): a family of kernels is reached through a value the caller chose, never through
a by-name dispatch over the whole family. The rule only cuts a family when the caller's choice is fixed at link
time. Measured (1.4), it is not for iconv: every root of the CJK and JIS tables (`fopen`'s `,ccs=`, gettext's
catalog charset and bound codeset, `iconv_open`) takes the charset name at run time, so each must reach every
codec, and the kit programs reach all three. Making gettext call the locale codec would break BIG5 and GBK
catalogs. Without a behaviour change, L3 cuts nothing in the kit, and the Unicode tables are used (1.4). L3 is
closed as measured.

Two other ways to cut the codec tables were considered:

* **Not taken:** a static-only difference (a static program gets the codecs only when it links `iconv_open`).
  A static program must not behave differently from a dynamic one.
* **Option, not started:** the built-in codec tables become installed data, mapped on first use as charmaps are.
  Gain: the CJK and JIS tables (about 640 KB, 1.4; their codec code not measured) leave the text of every
  static program that calls `fopen`, gettext or `iconv_open`, and the file of `libc.so.6`. A dynamic process
  maps those pages only when it uses them, so the gain there is size, not faults. Cost: a trusted data file,
  under the file trust rules (owner, root path and ownership checks, validity keyed on its inputs, cheap
  integrity checks on what is used, bounds-checked parsing that a hostile file cannot turn into a crash or a
  wrong mapping). Also, conversions to and from these sets then depend on the file being installed. Whether
  static-binary size is worth that is the owner's direction.

### L4: `.bss` by first use

Allocate the large, rarely used arrays (`classes::FILE_TABLES`, `classes::POOL`, `global_locale::SLOTS` beyond
the C slot, `heap::RESERVE_MEM`) at first use from the existing mapping primitive instead of `.bss`. Effect
(measured sizes, 1.5): up to about 600 KB of VmSize in every process, static and dynamic; no fault or count gain
expected (untouched `.bss` is never faulted). Lowest priority: VmSize only.

### Order and what each lever needs

L1 first: it is the structural fix, it is what makes chain 3 measurable in ordinary links, and it is independent of
the others. L2 is cheap and independent. L3 is closed: measured on the split archive, it cuts nothing without a
behaviour change (1.4). L4 last.
