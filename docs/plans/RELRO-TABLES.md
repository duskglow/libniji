# RELRO-TABLES: libc.so.6's relocated pointer tables, and how to make them relocation-free

Plan only; no product code changed. Premise (DYN-START-FAULTS, E1): a dynamic start writes about 10 relocated pages
of libc.so.6 against glibc's 6, and the largest pointer tables are the cause. Re-measured on current next: the
premise holds, with one correction (section 1: 11 faulted pages in libc's writable mapping, 8 of them in RELRO).
Clean room: the reference was observed only as a black box (its relocation table's page counts and a start's fault
map); no glibc source was read and no glibc symbol is used below.

## 0. Method and products

* libniji: next `ae9d4078b`, products built with the shipped profile (`NIJI_FULL_PROFILE=1 cargo xtask so`), Zen 1
  host. Reference: the distribution's glibc 2.39 libc.so.6 on the same host.
* Relocation page map: a decoder of libc.so.6's `.relr.dyn` (bitmap form) and `.rela.dyn` that maps every word the
  loader writes to its page, section and symbol. Attribution of anonymous data: the same decode over libniji's link
  input `target/product/libc-so-input.a` (every `.data.rel.ro*` input section: bytes, relocated words, what each
  relocation points at, which sections refer to it), and the strings each table's words point at.
* Fault map: `perf record -e page-faults -c 1 -d` of `ls --version` (`env -i PATH=/usr/bin:/bin LANG=en_US.UTF-8`),
  3 runs each, libniji started as `ld-linux-x86-64.so.2 --library-path <products> /usr/bin/ls`; each fault goes to
  the newest mapping holding its address. The three runs gave identical libc page sets.
* Skylake-SP was not measured. The written page set is a function of the relocation table alone: libniji's
  libc.so.6 has no `IRELATIVE` relocation and no CPU-dependent relocation, and the loader binds everything at load
  (`BIND_NOW`, eager RELR). The Zen 1 fault map matched the relocation map page for page. The code stories measure
  both hosts (section 4).

## 1. The pages

libc.so.6's writable segment starts with RELRO at a page boundary: `.data.rel.ro` 0x543000-0x549da8 (28,072 bytes),
`.got` 0x549da8-0x549f38 (400 bytes), `.dynamic` 0x549f38-0x54a0d8. Then `.data` (no relocation, D-X.224), `.data1`
0x564000-0x567000 (the written start-up cluster), `.bss`, `.lbss`.

Relocations: 1,577 RELR words, 44 `GLOB_DAT`, 3 `R_X86_64_64` and one `R_X86_64_NONE` at offset 0 (writes nothing).
1,625 distinct words, written to 10 pages; a start faults 11 pages of libc's writable mapping:

| page | written words | what is on it | start fault |
|---|---|---|---|
| 0x543000 | 150 | anonymous string tables; locale `C_SET` (12 words), time zones `UTC`/`UNIVERSAL` (3 each), `__niji_thread_db` (3) | write (relocation) |
| 0x544000 | 186 | anonymous tables only | write |
| 0x545000 | 172 | anonymous tables only | write |
| 0x546000 | 230 | anonymous tables; `users::{GROUP,PASSWD,SHADOW,GSHADOW}` (3 each) | write |
| 0x547000 | 257 | anonymous tables; XDR `MEM_OPS`, `REC_OPS`, `STDIO_OPS` (10 each, function pointers) | write |
| 0x548000 | 209 | anonymous tables only | write |
| 0x549000 | 287 + 47 `.got` | `sys_errlist` (132), `sys_siglist` (31), `sys_sigabbrev` (31), the `.got` | write |
| 0x54a000 | 0 | the tail of `.dynamic` (crosses the page) | read (the loader reading `.dynamic`) |
| 0x564000 | 10 | `.data1`: `h_errlist` (5), `tzname` (2), `stdin`, `obstack_alloc_failed_handler`, `DW.ref.rust_eh_personality` | write |
| 0x565000 | 1 | `.data1`: `stderr` | write |
| 0x566000 | 75 | `.data1`: `global_locale::C` (68 of its 368 words), six compat ctype pointers, `stdout` | write |

RELRO: 8 faults (7 written pages and the `.dynamic` read). `.data1`: 3. Of the 1,377 relocated words in
`.data.rel.ro`, 1,234 (90 %) lie in anonymous rustc data. Its relocated words are spread at 150 to 287 per page over
the whole span; no RELRO page is free of them.

The reference: 1,214 relocated words on 6 pages (its RELRO 11.4 KiB on 4 pages, 2 pages of `.data`); a start faults 7
pages of its writable mapping. The difference is size: libniji's RELRO span (`.data.rel.ro` + `.got`) is 28,472
bytes, the reference's 11.4 KiB. The words per page are similar.

Where the RELRO bytes come from (the link input; 29,376 input bytes against 28,072 linked, the rest dropped by
`--gc-sections`): 1,483 relocated words, of which 1,264 point into `.rodata` (string slices), 129 at text
(function pointers, vtables), 71 at other RELRO data (switch tables of strings), 7 at data. 190 anonymous sections hold
23,048 of the bytes.

## 2. The tables

All sizes are input bytes. "Read": who reads the table and how often.

| # | table (source) | bytes / words | element | read | can be relocation-free? |
|---|---|---|---|---|---|
| T1 | `ERRORS` (crates/core/src/diag.rs) | 4,288 / 268 | `Option<(&str, &str)>` x 134 (name, message) | strerror, strerror_r, perror, `%m`, strerrorname_np, strerrordesc_np: once per error reported, direct index | yes: offsets into one byte blob |
| T2 | errno `NAMES` (crates/kernel/src/errno_list.rs, `@generated` from the UAPI headers) | 3,144 / 131 | `(i32, &str)` | `Errno::name`: linear search, diagnostics only | yes; and its names duplicate T1's |
| T3 | `GLIBC_TUNABLE_TYPES` (crates/core/src/config.rs) | 1,640 / 41 | `(&[u8], TunableType)` | `glibc_tunable_type`: only while parsing `GLIBC_TUNABLES` | yes |
| T4 | DNS text tables (crates/core/src/names/dns/text.rs): RR type names and descriptions, `OPTIONS`, `RCODES`, `OPCODES` | 2,848 / 138 | `&[u8]` pairs, `(u64, &[u8])`, `(i32, &[u8])`, `&[u8]` | resolver debug printing (`fp_nquery`, `p_option`, `Line::put_v`) | yes |
| T5 | `PORTABLE` (crates/core/src/charmap/mod.rs) | 1,416 / 59 | `(&[u8], u8)` | `Charmap::parse` (charmap files) | yes |
| T6 | `ASCII_EQUIVALENTS` (crates/core/src/iconv/mod.rs) | 792 / 33 | `(u32, &str)` | `derived_translit` (iconv `//TRANSLIT`) | yes |
| T7 | `DESCRIPTIONS` (crates/legacy/src/signal_compat.rs) | 512 / 32 | `&[u8]` | psignal, psiginfo, sigdescr_np | yes |
| T8 | small cold string tables: regerror's messages (272 / 17), herror (80 / 5), fmtmsg (200 / 9), catopen, mntent | about 700 / 40 | `&[u8]` | error paths | yes |
| T9 | LLVM switch lookup tables (`.Lswitch.table.*`): `__fp_resstat`, `__p_option`, `__p_rcode`, `niji_semctl4` (2), `shmctl` (2), `msgctl` (2), `psiginfo`, `__libc_sa_len`, catalog and locale helpers | about 2,200 / 150 | pointers the compiler built from a `match` | the owning function | yes, by compiler option or source shape (S3) |
| T10 | start-up tables (`.data.rel.ro.local.niji_startup`: runtime start, locale, vdso, netdb, stdio compat, time zone loader) | about 3,500 / 200 | string slices, some function pointers | at every start or setlocale | possible, but costs start-up instructions: measure first (S5) |

Tables that stay pointers:

* `sys_errlist` (1,080 bytes), `sys_siglist` and `sys_sigabbrev` (520 each): exported objects of type
  `const char *const []`. Programs index them directly, so they must hold absolute pointers.
* XDR `MEM_OPS`, `REC_OPS`, `STDIO_OPS` (80 each): the operations table a public XDR handle points at, called through
  by programs. ABI, function pointers.
* Rust trait-object vtables (printf `format_long`/`format_walk`, scanf, time `format`: about 40 words): emitted by
  the language for `dyn` calls. Removing them means removing the `dyn` dispatch, a design change for 1 % of the bytes.
* `.got` (47 words: the library's references to interposable exported data) and `__niji_thread_db` (read by symbol
  from outside). Small per-object pointers (`C_SET`, `UTC`, the `users` tables, about 30 words) are not worth a change.

Precedent: ICONV-CJK-STARTUP already converted iconv's codec name table by hand (`NAME_BYTES` and `NAME_ROWS` in
crates/core/src/iconv/mod.rs: the `&[u8]` table is read at build time only, the program holds a byte blob and
`(u16, u8, Codec)` rows). That idiom is the plan's, made a shared primitive instead of repeated per table.

## 3. The plan

Arithmetic. RELRO starts on a page and is written in full, so the faults it costs are `ceil(span / 4096)` where the
span runs to the end of `.dynamic` (28,888 bytes now: 7 written pages and the `.dynamic` read). Removing `B` bytes
gives 7 pages at `B >= 216` (the `.dynamic` read lands on a written page), 6 at `B >= 4,312`, 5 at `B >= 8,408`, 4 at
`B >= 12,504`, 3 at `B >= 16,600`. A converted table leaves RELRO for `.rodata` (shared, read-only; read only when
used).

Placement alone gains nothing here. Every RELRO input section holds relocations (one without would be `.rodata`), the
loader applies all of them at load, and the written words are spread over every page. The span is already the minimum
`ceil(bytes / 4096)`. Grouping cannot separate the non-pointer half of a table (lengths, codes) from its pointers. The
`.dynamic` straddle (1 fault) is the only placement effect. GNU ld's default script puts `.dynamic` after `.got`, so
the first story's cut removes it at no extra cost.

Ranked by faults saved per unit of work (S = 1, M = 2) and risk:

| story | content | bytes out of RELRO | RELRO faults per start | read-path cost | size, risk |
|---|---|---|---|---|---|
| **S1** RELRO-STRPOOL-ERRNO | a shared const primitive: a byte blob and `(offset, length)` rows built at compile time from a `[&str; N]` const read only at build time, generalising iconv's idiom; T1 and T2 through it, with T2's names taken from one table (no second copy); the build guard (below) | 7,432 | 8 -> 6 (−2) | +1 to +2 instructions per lookup (an rip-relative base and an add instead of a pointer load); T2's linear search can become a direct index (fewer) | S-M, low: the texts are checked by existing strerror and errno-name tests |
| **S2** RELRO-STRPOOL-CORE | T3, T4, T5, T6 through the S1 primitive (all in crates/core) | 6,696 | 6 -> 4 (−2; −4 with S1) | same, on cold paths only | S, low |
| **S3** RELRO-SWITCH-TABLES | T9: first a probe of whether rustc's LLVM can emit position-relative switch lookup tables for this target (a 20-line crate with a `match` returning string slices, inspected for `R_X86_64_64` vs 32-bit relative entries, with and without the candidate codegen option); if an option does it, one build flag; if not, the 8 owners rewritten to return indices into an S1 pool | about 2,200 | 4 -> 3 only together with S4 (−1; −5 with S1, S2, S4): S1+S2+S3 is 16,328 bytes, 272 short of 16,600 | none with the flag; with the rewrite as S1 | S (flag) to M (rewrite); medium: with S4 the four give about 17,500 bytes, under 1 KiB over the threshold |
| **S4** RELRO-STRPOOL-LEGACY | T7, T8 (crates/legacy, crates/boundary) | about 1,200 | no page by itself; with S3 the third page | cold paths | S, low |
| **S5** (measure first) | T10, the start-up tables, only if counts show no start-up instruction rise | about 3,500 | 3 -> 2 only together with all of the above | on the start path: must be counted | M, medium |

Expected total, S1-S4: libc's RELRO faults per dynamic start 8 -> 3, −5 per start. That is 2 more than
the premise's "about 3", because the `.dynamic` straddle goes too. libc's writable mapping then faults 6 pages (3
RELRO + 3 `.data1`) against the reference's 7. Every number above is from input bytes and must be confirmed by the
build's page map (section 4). `--gc-sections` and padding move it by a few hundred bytes.

**The build guard (S1, enforced in code).** Extend `xtask/src/so/checks.rs` (beside `check_relocated_data`, D-X.224)
with two checks on the linked libc.so.6: (a) the RELRO span's page count, from the relocation table, at most a
bound kept in the tree and lowered by each story (a ratchet); (b) no `.data.rel.ro` input section with 8 or more
relocations into `.rodata` (a string table), except an allowlist naming the ABI objects of section 2. A new `&str`
table then fails the build with the primitive named in the message, instead of a fault that the nightly finds later.

**Story boundaries (one writer per area).** S1 touches crates/kernel (errno.rs and the errno generator; errno_list.rs
is `@generated`, so its generator changes), crates/core/src/diag.rs, the primitive's new module, and
xtask/src/so/checks.rs. S2: crates/core config.rs, names/dns/text.rs, charmap/mod.rs, iconv/mod.rs. It can be one
story (one crate, one idiom) and stacks on S1. S3: the build flags (xtask or `.cargo` config) or the 8 owner files.
Its probe decides the path, so it is its own story. S4: crates/legacy/src/signal_compat.rs and the boundary error
paths. It can share S2's run only if one writer holds both areas. S5: its own story, with start-up counts.

**Decisions for S1.** Where the primitive lives: it must be usable from crates/kernel (T2), so it goes in the lowest
crate, or each crate keeps a const builder. This is a one-line `D-` row, local and testable. Whether T1 reads
T2's names (one copy of 134 names): recommended, since it also shrinks `.rodata`.

**Tests per story.** Behaviour is unchanged and the existing tests cover it (strerror/perror/`%m` texts,
strerrorname_np, sigdescr_np, the resolver's text output, charmap parse, iconv translit, tunables parse). New: a unit
test per pool that every row read back at run time equals its build-time source (for all N rows), and the guard's
xtask unit tests (the RELR decoder on a crafted table, the allowlist, the page count). Plants: an off-by-one in the
builder's offsets, a dropped last row, a length taken from the wrong row, the guard's bound compared with `<`
instead of `<=`.

## 4. Measurement method for the code stories

1. **Deterministic, every build:** the guard's page map. RELRO span bytes, written pages and relocated words of
   libc.so.6. These are now 28,888 / 7 (+1 `.dynamic`) / 1,625. Each story states the before and after and lowers the
   guard's bound.
2. **The start rows:** `DYN_TRUE_BOUND` (exact) and `DYN_RATIO/true`, `DYN_RATIO/locale`, `DYN_RATIO/tool` in
   crates/products/tests/data/hot_text_bounds.tsv, checked by hot_text_products'
   `init_dynamic_startup_only_program_stays_within_its_page_fault_bound`. Each story lowers `DYN_TRUE_BOUND` by its
   saved pages (S1: −2) and tightens the ratio rows to the new measurement. Run per section 9 of the flow:
   `NIJI_FULL_PROFILE=1 cargo xtask so && NIJI_FULL_PROFILE=1 cargo xtask nextest --test hot_text_products`, plus
   `cargo xtask test`.
3. **Programs:** DYN-START-FAULTS' method on the kit's dynamic `ls`, `sed`, `gawk` and one more, `--version`, en and C,
   `perf stat -e page-faults` 5 runs median, plus the fault map of libc's writable mapping: expected 11 -> 9 (S1) ->
   7 (S2) -> 6 (S3 with S4) libc pages. Zen 1 and Skylake-SP hosts.
4. **Read path:** `cargo xtask bench --compare --counters` on strerror (S1) and on one converted lookup per story
   (S2). No row may get slower; the expected change is within ±2 instructions per call.

Not in this plan: `.data1`'s 3 pages (DYN-START-FAULTS F4: whether start-up code writes its pages anyway is not
measured; `global_locale::C` alone holds 68 relocated words across the page boundary at 0x566000), and ld.so's own
RELRO (DYN-START-FAULTS E5).
