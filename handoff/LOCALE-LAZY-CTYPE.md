# LOCALE-LAZY-CTYPE handoff

* Branch `task/locale-lazy-ctype`, stacked on `task/locale-start-footprint-2` (`ab744a128`, not landed yet). Role
  shiki sh4. Scratch `shiki:~/work/LOCALE-LAZY-CTYPE/` (`count.sh`, `rec.sh`, `base-so/`, `rec-base-*`, `rec-proto-*`).
* Rulings in force: #12928. The #3348 checks stay at load: a broken locale still makes setlocale/newlocale return
  NULL. Build-only laziness may land only if it saves at least 3 faults per en start on ls, sed and bash. Checks may
  move to the header only at the same strength. The catalog.rs follow-ups from the -2 review are part of this story.

## Step 1 measurements (base `ab744a128`, shiki, system ls/sed/bash `--version` through the products' loader)

Medians of 7 runs (faults / user instructions):

| | ls C | ls en | sed C | sed en | bash C | bash en |
|---|---|---|---|---|---|---|
| libniji | 117 / 541k | 145 / 631k | 127 / 707k | 144 / 779k | 123 / 610k | 143 / 694k |
| glibc | 80 / 351k | 90 / 504k | 83 / 490k | 95 / 656k | 99 / 412k | 110 / 574k |

perf-stat fault totals move by +-4 between runs, so the decisions below use per-page fault maps, which are exact.
ls en, en-only pages:
* archive, 9 pages: find_named 2, replace 2, LC_CTYPE table checks 3 (`CtypeFile::parse`, ctype file +0x25000,
  +0x52000, +0x65000), Collate::parse 1, fill_table 1;
* perm chunk, 3 pages: memset, intern_locked, copy_avx2.

Callgrind (keke, kit-final ls en): `CtypeFile::parse` 8.7k, `intern_locked` 22.5k of 366k instructions.

Build-only upper bound: a throwaway build skipped every non-LC_CTYPE item table at intern, with all checks kept.
It was synced and built but never committed. Fault maps, 3 runs each:
* archive 9 -> 8;
* perm functions 4 -> 2 (bash 5 -> 3);
* all anon faults: ls -0.7, sed -1.7, bash -1.0. The freed perm pages are touched later by other allocations.

That is about -2 per en start at best, under the 3-fault bar, so lazy per-category tables are not built (#12928
point 2). The upper bound saved about 15k instructions per en start but no fault.

The check pages (#12928 point 3): `Table3::parse` reads each table's own header words, which sit in the table body,
not in the category header (shift1 +0, bound +4, shift2 +8, mask2 +12, mask3 +16). It checks shifts < 32 and that
the level-1 array fits in the item. The offsets and lengths in the category header cannot answer that at the same
strength, so the checks stay where they are.

The first prototype, which also skipped the checks, was refused by the permission classifier (see the report). It
was not run in any other form.

## What landed here (catalog.rs follow-ups, #12928 point 4)

* `intl::Host::load_text` (alias file): read once into its NUL-terminated copy, never mapped, no probe read.
  `Host::load` (catalogs, catopen): mmap, last byte read through the mapping. Unterminated: unmap and copy, as before
  the -2 change. `crates/legacy/src/intl.rs` is outside the brief's Touches list: the trait needed the second entry.
* Guard: `s07_locale_clauses::catalog_images_touch_each_file_page_once` (selftest counters `FILE_MAPS`, `READS`).
  Plants in `handoff/LOCALE-LAZY-CTYPE-plants.txt`.
* Reading the last byte through the mapping is what the code did before the -2 change. A file truncated between
  fstat and that read raises SIGBUS. Every later read of a mapped catalog has the same exposure, so this adds no new
  one, but it is a trust-boundary item for the threat-model story.

## Final-head results

* Gate `locale-lazy-ctype-gate-2` green (7004 tests, 0 failed). Plants `locale-lazy-ctype-plants-2` caught 2 of 2
  (`handoff/LOCALE-LAZY-CTYPE-plants-results.txt`).
* Start counts, head against base (shiki, 2 x 7-run medians): user instructions equal within 60 on all six rows.
  Fault totals are within the +-4 noise band, but bash en fault maps (5 runs each) read head 143,147,143,145,143
  against base 141,140,144,142,142. Per function, head has one more libc text fault: `printf::render_simple`
  2 against 1, plus `__gettimeofday`. The new catalog functions move start-up code across a page boundary. This is
  a measured row that got worse, so the catalog follow-up needs a layout pass (developer flow section 9) before it
  lands. Not done in this run because the context budget ran out.
* `init_short_programs` unchanged at 358 of 358 (its program never reads a catalog or the alias file).

## Exact next step

Catalog follow-up: run the section 9 layout check on bash en and fix the +1 libc text fault, then land. Laziness: closed at under 3 faults. The en-minus-C gap is now mostly the archive (find_named,
replace, the checks that stay) and gettext state. A further gain needs a different route, such as fewer archive
pages per name lookup.
