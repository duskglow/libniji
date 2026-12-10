# LIBC-DATA-STARTUP-PAGES: libc.so.6's relocated and exported writable objects in its start-up cluster

**Branch** `task/libc-data-startup-pages` from origin/next dc4cb6ded. Code 4c09d2751 + cb6c2286b; this note and
`handoff/reports/LIBC-DATA-STARTUP-PAGES.json` on top. Decision row D-X.224 (reserved).

## Page map (mei, Skylake-SP; release products of next dc4cb6ded; ASLR off, empty env)

Dynamic relocation targets of libc.so.6 outside RELRO (`relmap.py`: RELR + RELA decoded, mapped to `.symtab`):

| page | section | relocations | objects |
|---|---|---|---|
| first of `.data` | .data | 1 | `DW.ref.rust_eh_personality` |
| mid `.data` | .data | 7 | `h_errlist` 5, `stdin`, `obstack_alloc_failed_handler` |
| last of `.data` | .data / .data1 | 8 | compat ctype table pointers (6), `tzname` (in .data1) |
| 2 pages | .data1 | 70 | `global_locale::C` 68, `stdout`, `stderr` |

The objects are in plain `.data.<symbol>` input sections (the C layer is compiled into a Rust crate object), so no
`.data.rel*` section-name pattern selects them; `.data1` (12160 bytes) had only 128-byte alignment in libc.so.6
(no start object; its anchor aligned only `.rodata1`), 4 pages.

`perf record -e page-faults -d` of `ls --version` after step 1 (relocated objects only): the two `.data` pages it
freed were still touched, by `__fpu_control` (the library's start: every process) and `optind` (the loader's
copy relocation of ls, plus libc's getopt). In the base, relocation had already faulted those pages, hiding them.
So step 2 moves every exported `.data` object too (a copy relocation reads it at start in any program that
refers to it).

## What changed

* `xtask/src/coldbss.rs` `relocated_data` / `move_relocated_data` / `move_relocated_data_object`: in
  libc.so.6's own input copy (`libc-so-input.a`) and its compat object (linked into libc.so.6 only), every
  `.data.<symbol>` section with a relocation section, or whose symbol the library exports
  (`spec/abi/versions.tsv`), is renamed `.data1` (never `.data.rel.ro*`). libc.a is not touched.
* `csys/src/machine/entry.S` (`-DNIJI_LIBC_SO` anchor): `.data1` starts on 4 KiB (gap under a page: one
  writable PT_LOAD).
* `xtask/src/so.rs` `check_relocated_data`: the build refuses a libc.so.6 with a RELR/RELA target inside
  `.data` or `.data1` off a page; `relr_targets` decodes DT_RELR.
* Tests (xtask unit): `relocated_data_picks_data_sections_with_relocations`, `relr_targets_decodes_addresses_and_bitmaps`,
  `relocated_data_errors_names_relocations_into_data`.

## Numbers

RESULTS

## Do not redo

* A linker-script fragment selecting `.data.rel*`: the archive has no such non-RELRO input sections.
* Measuring with the 11-20 kits: the programs' crt objects differ; `meas.sh` (scratch, copied to
  mei:~/work/libc-data-startup-pages/) repoints the base kit (same-length path rewrite) at new products.
