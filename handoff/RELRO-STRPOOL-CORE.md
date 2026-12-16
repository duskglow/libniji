# RELRO-STRPOOL-CORE (docs/plans/RELRO-TABLES.md S2): handoff

Branch `task/relro-strpool-core`; code head dcc49d433 (later commits: handoff only). Role: keke:~/w/n1 (Zen 1, EPYC 7551).
Commit 748e34c9b is the change; e80bdb5fb restores next's files that 748e34c9b's tree had reverted (a soft
reset onto a freshly fetched origin/next). The branch's diff against next is the story's 15 files only.

## Done

* **CR-RELRO-STRPOOL-ERRNO-3-R2 (blocking).** The page bound travels in `LibcSoChecks::relro_pages`
  (`relro_bound(profile)`: `LIBC_RELRO_PAGES` for the shipped profile) and `check_libc_so`, which both links run,
  applies it (`relro_bound_errors`). The relinked library the traced build publishes is held to it; so.rs no longer
  applies it beside the first link only. Test: `relro_bound_holds_for_the_shipped_profile_on_every_link`.
* **S2.** T3 tunable names, T4 resolver printer names (type, class, rcode, opcode, option), T5 portable names,
  T6 ASCII equivalents are `str_pool!` pools; each source stays a `const` read at build time (column `const fn`s
  next to each table), keys/numbers/types are plain arrays. `__p_type_syms`, `__p_class_syms`, `_res_opcodes`
  (exported, ABI) keep pointers and are still const-built from `TYPE_SYMS`/`CLASS_SYMS`/`OPCODES`.
  `sym_of` is replaced by `sym_name` (pool lookup); rcode 11's empty name is an absent row read back as `"\0"`.
* **Measured (Zen 1, keke).** Guard page map: RELRO 6 -> **5** pages, span 0x4238 (16,952) bytes, 5 written,
  974 relocated words; string-table words 598 -> **327** (= T3 41 + T4 138 + T5 59 + T6 33). Start rows,
  `hot_text_products`: mode true release 45 -> 44, fast 47 -> 46 faults (exact); ratios fast 959/1031/1107,
  release 917/1000/1076 (true/locale/tool). Bounds: `LIBC_RELRO_PAGES` 5, `LIBC_RELRO_STRING_WORDS` 327,
  `DYN_TRUE_BOUND` =46/44, DYN_RATIO true/locale/tool 1292/1365/1395 (one reference page lower each).
* **S1 note 2.** UAPI `asm-generic/errno-base.h`, `errno.h` pinned in `spec/errno/` (linux-libc-dev 6.8.0-151);
  `errno-gen` reads them by default; `errno-gen-check` is a static check (`errno_gen::STATIC_CHECKS`).
* **S1 note 4.** Plants: dropped pool row, allowlist removed (handoff/RELRO-STRPOOL-CORE-plants.txt, 8 plants: 8 CAUGHT in relro-strpool-core-plants-3; gate-3 green; both reran as -4 on the final head). The start rows were measured by relro-strpool-core-counts on a WIP head with the same library code.

## Short of target / not done

* **4 pages expected, 5 reached:** the span is 568 bytes over the 4-page line. Left in RELRO input (14,272 bytes):
  `.data.rel.ro.local.niji_startup` 5,600 (T10, S5), one merged anonymous block of 4,112 (vtables and string
  slices of the fat-LTO unit, not attributed further), switch tables about 1,500 (T9, S3). S3 alone would cross
  the line.
* **Not measured:** ls/sed/gawk `--version` fault maps (en and C) on Zen 1 and Skylake-SP; Skylake-SP at all.
  Read-path counters: no bench row reaches a converted lookup (resolver printers, tunables parse, charmap names,
  translit). Cost by construction: one row load and a base add per read, the linear scans now walk dense key arrays.
* `affected` rows for `spec/errno/` -> `errno-gen-check` (xtask/src/affected/select.rs) and `CHEAP_STEPS`
  (precheck.rs) are outside this story's Touches; static runs the check.
* INFORMATIONAL: `init_first_localtime_r*` read 1323/1291 of 1259 (non-blocking warn on this host).

## Next step

Land S2 once gate and plants are green. Then S3 (switch tables) for the 4th page.
